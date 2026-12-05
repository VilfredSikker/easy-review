// er-arch-extract: a web UI string that names a Tauri command is a backend call only where it can be one.
//   node --test 'tools/er-arch-map/test/*.test.mjs'
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const script = path.join(path.dirname(path.dirname(fileURLToPath(import.meta.url))), 'er-arch-extract.mjs');
let dir, j;
const put = (rel, text) => { fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true }); fs.writeFileSync(path.join(dir, rel), text); };
const git = (...a) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', '-c', 'commit.gpgsign=false', ...a], { cwd: dir, stdio: 'pipe' });

before(() => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-ipc-'));
  put('Cargo.toml', '[package]\nname = "app"\nversion = "0.1.0"\n');
  put('src/main.rs', '#[tauri::command]\nfn mark_reviewed() {}\n#[tauri::command]\nfn unmark_reviewed() {}\n#[tauri::command]\nfn refresh_diff() {}\nfn main() {}\n');
  put('package.json', '{"name":"ui","dependencies":{"@tauri-apps/api":"2"}}');
  put('ui/store.ts', [
    'import { invoke } from "@tauri-apps/api/core";',
    'export async function cmd(command: "mark_reviewed" | "unmark_reviewed", path: string) {',
    '  const on = command === "mark_reviewed";',
    '  await invoke(command, { path, on });',
    '}',
    'export const refresh = () => invoke("refresh_diff");',
    'export const SLOW = new Set(["refresh_diff", "mark_reviewed"]);',
    'export const toggle = (r: boolean) => cmd(r ? "unmark_reviewed" : "mark_reviewed", "a");',
    'export const pick = (r: boolean) => { const c = r ? "refresh_diff" : "mark_reviewed"; return invoke(c); };',
    '',
  ].join('\n'));
  put('ui/app.ts', [
    'import { invoke } from "@tauri-apps/api/core";',
    'class App {',
    '  async cmd(name: string, args?: Record<string, unknown>) {',
    '    return invoke(name, args);',
    '  }',
    '  pushLog(level: string, what: string) { console.log(level, what); }',
    '}',
    'export const app = new App();',
    '',
  ].join('\n'));
  put('ui/view.ts', [
    'import { app } from "./app";',
    'export const go = () => app.cmd("refresh_diff");',
    'export const log = () => app.pushLog("error", "mark_reviewed");',
    '',
  ].join('\n'));
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
  const out = path.join(dir, 'out.er-arch.json');
  execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe' });
  j = JSON.parse(fs.readFileSync(out, 'utf8'));
});
after(() => { if (dir) fs.rmSync(dir, { recursive: true, force: true }); });

test('a command name compared, in a type union or in a Set is not a backend call; one passed or assigned for a call is', () => {
  const s = j.files.findIndex((f) => f[0] === 'ui/store.ts');
  // lines 6 (invoke), 8 and 9 (both branches of each ternary reach invoke); an edge lists at most 3 lines
  const ipc = j.edges.filter((e) => e[0] === s && e[2] === 'ipc');
  assert.equal(ipc.reduce((n, e) => n + e[4], 0), 5);
  assert.deepEqual(ipc.flatMap((e) => e[6]).sort((a, b) => a - b), [6, 8, 8]);
});

test('a name passed to a wrapper is called by the file whose function invokes; a name passed to a logger calls nothing', () => {
  const ipcOf = (rel) => { const k = j.files.findIndex((f) => f[0] === rel); return j.edges.filter((e) => e[0] === k && e[2] === 'ipc').map((e) => [e[5].map((s) => s[0]).join(), e[6]]); };
  assert.deepEqual(ipcOf('ui/view.ts'), []);
  assert.deepEqual(ipcOf('ui/app.ts'), [['command "refresh_diff"', [4]]]);
});
