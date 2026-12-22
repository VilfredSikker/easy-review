import type { FileView } from "./pageTypes";
import type { UsageLine } from "./referenceUsages";

export type SearchableFile = Pick<FileView, "path" | "cache_key" | "is_lazy_stub" | "compacted">;

export function unsearchedCount(files: readonly SearchableFile[]): number {
  return files.filter((f) => f.is_lazy_stub || f.compacted).length;
}

export function searchNote(loading: boolean, files: readonly SearchableFile[]): string | null {
  const count = unsearchedCount(files);
  if (count === 0) return null;
  const noun = count === 1 ? "file" : "files";
  return loading ? `searching ${count} ${noun}` : `${count} ${noun} not searched`;
}

export class SearchLoads {
  private readonly asked = new Set<string>();
  private readonly loaded = new Set<string>();
  private context = "";

  constructor(private readonly batchSize: number) {}

  reset(): void {
    this.asked.clear();
    this.loaded.clear();
  }

  next<F extends SearchableFile>(context: string, files: readonly F[], from: string | null = null): F[] {
    if (context !== this.context) {
      this.context = context;
      this.reset();
    }
    const start = Math.max(0, files.findIndex((f) => f.path === from));
    const batch: F[] = [];
    let evicted = false;
    for (let i = 0; i < files.length; i++) {
      const file = files[(start + i) % files.length];
      if (file.compacted) continue;
      if (!file.is_lazy_stub) this.loaded.add(file.cache_key);
      else if (this.loaded.has(file.cache_key)) evicted = true;
      else if (batch.length < this.batchSize && !this.asked.has(file.cache_key)) batch.push(file);
    }
    if (evicted) return [];
    for (const file of batch) this.asked.add(file.cache_key);
    return batch;
  }
}

function sameLine(a: UsageLine, b: UsageLine): boolean {
  return a.filePath === b.filePath && a.hunkIdx === b.hunkIdx && a.lineIdx === b.lineIdx;
}

export function keptStop(before: readonly UsageLine[], after: readonly UsageLine[], active: number): number {
  const stop = before[active];
  if (!stop) return active;
  const first = after.findIndex((line) => sameLine(line, stop));
  if (first < 0) return active;
  return first + active - before.findIndex((line) => sameLine(line, stop));
}

interface LaidRows {
  rows: readonly { identity: string; filePath: string }[];
  offsets: ArrayLike<number>;
  fileStartRow: ReadonlyMap<string, number>;
}

export function rowShift(before: LaidRows, after: LaidRows, topRow: number): number {
  const row = before.rows[topRow];
  if (!row) return 0;
  const same = after.rows.findIndex((r) => r.identity === row.identity);
  if (same >= 0) return after.offsets[same] - before.offsets[topRow];
  const was = before.fileStartRow.get(row.filePath);
  const now = after.fileStartRow.get(row.filePath);
  return was === undefined || now === undefined ? 0 : after.offsets[now] - before.offsets[was];
}
