import type { Hunk } from "$lib/protocol/generated/Hunk";

export const HUNK_CACHE_BYTES = 48 * 1024 * 1024;

export function hunkBytes(hunks: readonly Hunk[]): number {
  let bytes = 0;
  for (const hunk of hunks) {
    bytes += 64 + hunk.header.length * 2;
    for (const line of hunk.lines) bytes += 48 + line.text.length * 2;
  }
  return bytes;
}

export class HunkCache {
  private readonly entries = new Map<string, { hunks: Hunk[]; bytes: number }>();
  private total = 0;

  constructor(private readonly limit = HUNK_CACHE_BYTES) {}

  get(hash: string): Hunk[] | undefined {
    const entry = this.entries.get(hash);
    if (!entry) return undefined;
    this.entries.delete(hash);
    this.entries.set(hash, entry);
    return entry.hunks;
  }

  has(hash: string): boolean {
    return this.entries.has(hash);
  }

  put(hash: string, hunks: Hunk[]): void {
    const held = this.entries.get(hash);
    if (held) {
      this.entries.delete(hash);
      this.total -= held.bytes;
    }
    const bytes = hunkBytes(hunks);
    this.entries.set(hash, { hunks, bytes });
    this.total += bytes;
    for (const [oldest, entry] of this.entries) {
      if (this.total <= this.limit || oldest === hash) break;
      this.entries.delete(oldest);
      this.total -= entry.bytes;
    }
  }

  get bytes(): number {
    return this.total;
  }

  get size(): number {
    return this.entries.size;
  }
}
