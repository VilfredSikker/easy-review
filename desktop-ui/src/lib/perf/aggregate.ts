export interface KindSummary {
  kind: string;
  count: number;
  timed: number;
  total_ms: number;
  max_ms: number;
  p95_ms: number;
}

interface Series {
  t: number[];
  ms: number[];
  head: number;
}

export function p95(values: readonly number[]): number {
  if (values.length === 0) return 0;
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.max(0, Math.ceil(sorted.length * 0.95) - 1)];
}

function round1(n: number): number {
  return Math.round(n * 10) / 10;
}

export class PerfAggregator {
  private readonly series = new Map<string, Series>();

  constructor(
    readonly windowMs: number,
    private readonly maxPerKind = 4096,
  ) {}

  record(kind: string, ms: number | null, now: number): void {
    let s = this.series.get(kind);
    if (!s) {
      s = { t: [], ms: [], head: 0 };
      this.series.set(kind, s);
    }
    s.t.push(now);
    s.ms.push(ms ?? Number.NaN);
    if (s.t.length - s.head > this.maxPerKind) s.head = s.t.length - this.maxPerKind;
    this.prune(s, now);
  }

  summary(now: number): KindSummary[] {
    const out: KindSummary[] = [];
    for (const [kind, s] of this.series) {
      this.prune(s, now);
      const count = s.t.length - s.head;
      if (count === 0) {
        this.series.delete(kind);
        continue;
      }
      const timedValues = s.ms.slice(s.head).filter((v) => !Number.isNaN(v));
      const total = timedValues.reduce((a, b) => a + b, 0);
      out.push({
        kind,
        count,
        timed: timedValues.length,
        total_ms: round1(total),
        max_ms: round1(timedValues.length ? Math.max(...timedValues) : 0),
        p95_ms: round1(p95(timedValues)),
      });
    }
    return out.sort((a, b) => b.total_ms - a.total_ms || b.count - a.count);
  }

  clear(): void {
    this.series.clear();
  }

  private prune(s: Series, now: number): void {
    const cutoff = now - this.windowMs;
    while (s.head < s.t.length && s.t[s.head] < cutoff) s.head += 1;
    if (s.head > 1024 && s.head * 2 > s.t.length) {
      s.t.splice(0, s.head);
      s.ms.splice(0, s.head);
      s.head = 0;
    }
  }
}
