import { profileRequested } from "$lib/profileLog";
import { PERF_LIMITS, perfState, recordMark } from "./recorder";

export type SpanEnd = (fields?: Record<string, string | number | boolean>) => number;

const noopEnd: SpanEnd = () => 0;

export const spanLogSink = {
  log: (line: Record<string, string | number | boolean>): void => {
    console.info("[er-perf]", line);
  },
};

function finish(
  kind: string,
  started: number,
  fields?: Record<string, string | number | boolean>,
): number {
  const now = performance.now();
  const ms = now - started;
  recordMark(kind, ms, now);
  if (ms >= PERF_LIMITS.spanLogMs && perfState.limiter.allow(`span:${kind}`, 5)) {
    spanLogSink.log({ event: "slow_span", kind, ms: Math.round(ms * 10) / 10, ...fields });
  }
  return ms;
}

export function profileMark(kind: string): void {
  if (!profileRequested()) return;
  recordMark(kind, null);
}

export function profileStart(kind: string): SpanEnd {
  if (!profileRequested()) return noopEnd;
  const started = performance.now();
  let done = false;
  return (fields) => {
    if (done) return 0;
    done = true;
    return finish(kind, started, fields);
  };
}

export function profileSpan<T>(kind: string, fn: () => T): T {
  if (!profileRequested()) return fn();
  const started = performance.now();
  try {
    return fn();
  } finally {
    finish(kind, started);
  }
}
