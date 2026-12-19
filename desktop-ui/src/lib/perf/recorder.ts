import { PerfAggregator } from "./aggregate";
import { RateLimiter } from "./rateLimit";

export const PERF_LIMITS = {
  windowMs: 60_000,
  stallMs: 50,
  spanLogMs: 16,
  markLookbackMs: 250,
  summaryEveryMs: 30_000,
  keptStalls: 50,
};

export interface MarkCount {
  kind: string;
  count: number;
  last_ago_ms: number;
}

export class MarkRing {
  private readonly kinds: string[];
  private readonly times: Float64Array;
  private next = 0;
  private size = 0;

  constructor(readonly capacity = 512) {
    this.kinds = new Array<string>(capacity);
    this.times = new Float64Array(capacity);
  }

  push(kind: string, t: number): void {
    this.kinds[this.next] = kind;
    this.times[this.next] = t;
    this.next = (this.next + 1) % this.capacity;
    this.size = Math.min(this.size + 1, this.capacity);
  }

  between(from: number, to: number): MarkCount[] {
    const byKind = new Map<string, MarkCount>();
    for (let i = 0; i < this.size; i += 1) {
      const idx = (this.next - 1 - i + this.capacity) % this.capacity;
      const t = this.times[idx];
      if (t < from || t > to) continue;
      const kind = this.kinds[idx];
      const seen = byKind.get(kind);
      if (seen) seen.count += 1;
      else byKind.set(kind, { kind, count: 1, last_ago_ms: Math.round(to - t) });
    }
    return [...byKind.values()];
  }

  clear(): void {
    this.next = 0;
    this.size = 0;
  }
}

export type PerfFields = Record<string, string | number | boolean | null>;

export interface StallRecord extends PerfFields {
  kind: string;
  ms: number;
  at_ms: number;
}

export interface StallEntry {
  record: StallRecord;
  marks: MarkCount[];
}

export const perfState = {
  aggregator: new PerfAggregator(PERF_LIMITS.windowMs),
  marks: new MarkRing(),
  stalls: [] as StallEntry[],
  limiter: new RateLimiter(),
};

export function recordSample(kind: string, ms: number | null, now = performance.now()): void {
  perfState.aggregator.record(kind, ms, now);
}

export function recordMark(kind: string, ms: number | null, now = performance.now()): void {
  perfState.marks.push(kind, now);
  perfState.aggregator.record(kind, ms, now);
}

export function recordStall(entry: StallEntry): void {
  perfState.stalls.push(entry);
  if (perfState.stalls.length > PERF_LIMITS.keptStalls) perfState.stalls.shift();
}

export function resetPerfState(): void {
  perfState.aggregator.clear();
  perfState.marks.clear();
  perfState.stalls.length = 0;
}
