export interface RenameSpans {
  old: [number, number];
  new: [number, number];
}

export function renameSpans(was: string, now: string): RenameSpans {
  let pre = 0;
  const max = Math.min(was.length, now.length);
  while (pre < max && was[pre] === now[pre]) pre++;
  let suf = 0;
  while (suf < max - pre && was[was.length - 1 - suf] === now[now.length - 1 - suf]) suf++;
  return { old: [pre, was.length - suf], new: [pre, now.length - suf] };
}

export function splitSpan(text: string, span: [number, number]): [string, string, string] {
  return [text.slice(0, span[0]), text.slice(span[0], span[1]), text.slice(span[1])];
}

function dirOf(p: string): string {
  return p.slice(0, p.lastIndexOf("/") + 1);
}

export function renamedFromLabel(oldPath: string, path: string): string {
  return dirOf(oldPath) === dirOf(path) ? oldPath.slice(dirOf(oldPath).length) : oldPath;
}

export interface RenameHeader {
  old: [string, string, string];
  new: [string, string, string];
  crossDir: boolean;
}

export function renameHeader(oldPath: string, path: string): RenameHeader {
  const crossDir = dirOf(oldPath) !== dirOf(path);
  const oldLabel = renamedFromLabel(oldPath, path);
  const newLabel = crossDir ? path : path.slice(dirOf(path).length);
  const spans = renameSpans(oldLabel, newLabel);
  return { old: splitSpan(oldLabel, spans.old), new: splitSpan(newLabel, spans.new), crossDir };
}

export function similarityLabel(similarity: number | null | undefined): string {
  return similarity == null ? "" : `similarity ${Math.round(similarity)}%`;
}
