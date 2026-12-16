import type { KindSummary } from "./aggregate";
import { PERF_LIMITS, perfState, type StallRecord } from "./recorder";

export interface PerfDump {
  window_ms: number;
  at_ms: number;
  observers: string[];
  user_agent: string;
  kinds: KindSummary[];
  stalls: StallRecord[];
}

const COLUMNS = ["kind", "count", "timed", "total_ms", "max_ms", "p95_ms"] as const;

export function formatTable(rows: readonly KindSummary[]): string {
  const cells = rows.map((r) => COLUMNS.map((c) => String(r[c])));
  const widths = COLUMNS.map((c, i) => Math.max(c.length, ...cells.map((row) => row[i].length)));
  const line = (vals: readonly string[]) =>
    vals.map((v, i) => (i === 0 ? v.padEnd(widths[i]) : v.padStart(widths[i]))).join("  ");
  return [line(COLUMNS), ...cells.map(line)].join("\n");
}

export function buildDump(now: number, observers: string[]): PerfDump {
  return {
    window_ms: PERF_LIMITS.windowMs,
    at_ms: Math.round(now),
    observers,
    user_agent: globalThis.navigator?.userAgent ?? "",
    kinds: perfState.aggregator.summary(now),
    stalls: perfState.stalls.map((s) => s.record),
  };
}
