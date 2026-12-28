import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { repo, script } from './fixture.mjs';

let r;
const draftFile = () => path.join(r.outDir, 'out.architecture.draft.json');
const strip = (j) => { const c = structuredClone(j); delete c.repo.generatedAt; return c; };
const bytes = () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-bytes-'));
  try {
    const out = path.join(dir, 'm.er-arch.json');
    execFileSync(process.execPath, [script, r.dir, '-o', out], { stdio: 'pipe' });
    const j = JSON.parse(fs.readFileSync(out, 'utf8'));
    delete j.repo.generatedAt;
    return [JSON.stringify(j), fs.readFileSync(path.join(dir, 'm.architecture.draft.json'), 'utf8')];
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
};

before(() => {
  r = repo('er-arch-draft-');
  r.put('Cargo.toml', '[workspace]\nmembers = ["crates/core", "crates/app"]\n');
  r.put('crates/core/Cargo.toml', '[package]\nname = "core"\nversion = "0.1.0"\n');
  r.put('crates/core/src/lib.rs', 'pub fn core() {}\n');
  r.put('crates/app/Cargo.toml', '[package]\nname = "app"\nversion = "0.1.0"\n\n[dependencies]\ncore = { path = "../core" }\n');
  r.put('crates/app/src/main.rs', 'use core::core;\nfn main() { core(); }\n');
  r.put('web/package.json', '{"name":"web"}');
  r.put('web/src/index.ts', "import { a } from './lib/a';\nexport const x = a;\n");
  r.put('web/src/lib/a.ts', 'export const a = 1;\n');
  r.commit('fixture');
});
after(() => r?.cleanup());

test('without an architecture.json the extractor writes a draft beside the output', () => {
  const j = r.extract();
  assert.equal(j.model.source, 'inferred');
  assert.equal(fs.existsSync(draftFile()), true);
  const d = JSON.parse(fs.readFileSync(draftFile(), 'utf8'));
  assert.deepEqual(d.parts.map((p) => p.id).sort(), j.parts.map((p) => p.id).sort());
  assert.deepEqual(d.layers, j.inferredLayers);
  assert.deepEqual(d.nonFunctional, { test: [], generated: [], dev: [], tooling: [] });
});

test('saving the draft as architecture.json declares the same parts and keeps every file where it was', () => {
  const inferred = r.extract(), draft = fs.readFileSync(draftFile(), 'utf8');
  r.put('architecture.json', draft);
  const declared = r.extract();
  assert.equal(declared.model.source, 'declared');
  assert.equal(declared.model.file, 'architecture.json');
  assert.deepEqual(declared.parts.map((p) => [p.id, p.layer]), JSON.parse(draft).parts.map((p) => [p.id, p.layer]).sort((a, b) => (a[0] < b[0] ? -1 : 1)));
  assert.deepEqual(declared.files.map((f) => [f[0], f[1]]), inferred.files.map((f) => [f[0], f[1]]));
  assert.deepEqual(declared.edges, inferred.edges);
});

test('a repository that already has an architecture.json gets no draft', () => {
  fs.rmSync(draftFile());
  r.extract();
  assert.equal(fs.existsSync(draftFile()), false);
  fs.rmSync(path.join(r.dir, 'architecture.json'));
});

test('two runs over the same commit give byte-identical output, apart from the timestamp', () => {
  const a = bytes(), b = bytes();
  assert.equal(a[0], b[0]);
  assert.equal(a[1], b[1]);
});

test('the timestamp is the only field that differs between two runs', () => {
  const a = r.extract(), b = r.extract();
  assert.deepEqual(strip(a), strip(b));
});
