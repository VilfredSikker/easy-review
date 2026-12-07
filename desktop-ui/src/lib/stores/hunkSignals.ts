import type { Hunk } from "$lib/protocol/generated/Hunk";
import { HunkCache } from "$lib/hunkCache";

export interface Signal {
  read(): void;
  bump(): void;
}

export class TrackedHunkCache extends HunkCache {
  private readonly known = new Set<string>();
  private touched: string[] = [];

  override put(hash: string, hunks: Hunk[]): void {
    const before = this.size;
    const fresh = !this.has(hash);
    super.put(hash, hunks);
    if (this.size !== before + (fresh ? 1 : 0)) {
      for (const held of this.known) {
        if (this.has(held)) continue;
        this.known.delete(held);
        this.touched.push(held);
      }
    }
    this.known.add(hash);
    this.touched.push(hash);
  }

  drain(): string[] {
    const touched = this.touched;
    this.touched = [];
    return touched;
  }
}

export class HunkSignals {
  private readonly byHash = new Map<string, Signal>();
  private readonly wanted = new Set<string>();
  private readonly missing: Signal;

  constructor(private readonly signal: () => Signal) {
    this.missing = signal();
  }

  read(hash: string): void {
    const held = this.byHash.get(hash);
    if (held) {
      held.read();
      return;
    }
    this.wanted.add(hash);
    this.missing.read();
  }

  moved(hashes: Iterable<string>): number {
    let woke = 0;
    let missed = false;
    for (const hash of new Set(hashes)) {
      const held = this.byHash.get(hash);
      if (held) {
        held.bump();
        woke += 1;
      } else {
        this.byHash.set(hash, this.signal());
      }
      if (this.wanted.delete(hash)) missed = true;
    }
    if (missed) {
      this.wanted.clear();
      this.missing.bump();
    }
    return woke + (missed ? 1 : 0);
  }
}
