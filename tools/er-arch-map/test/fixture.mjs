import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const script = path.join(path.dirname(path.dirname(fileURLToPath(import.meta.url))), 'er-arch-extract.mjs');

export function repo(prefix) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), prefix));
  const put = (rel, text) => { fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true }); fs.writeFileSync(path.join(dir, rel), text); };
  const git = (...a) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', '-c', 'commit.gpgsign=false', ...a], { cwd: dir, stdio: 'pipe', encoding: 'utf8' }).trim();
  const commit = (msg) => { git('add', '-A'); git('commit', '-q', '-m', msg); };
  const outDir = dir + '-out';
  const extract = (...args) => {
    fs.mkdirSync(outDir, { recursive: true });
    const out = path.join(outDir, 'out.er-arch.json');
    execFileSync(process.execPath, [script, dir, '-o', out, ...args], { stdio: 'pipe' });
    return JSON.parse(fs.readFileSync(out, 'utf8'));
  };
  const cleanup = () => { fs.rmSync(dir, { recursive: true, force: true }); fs.rmSync(outDir, { recursive: true, force: true }); };
  git('init', '-q', '-b', 'main');
  return { dir, outDir, put, git, commit, extract, cleanup };
}

export const fileIndex = (j, rel) => j.files.findIndex((f) => f[0] === rel);
