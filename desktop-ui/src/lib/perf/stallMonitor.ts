import { PERF_LIMITS, perfState, recordSample, recordStall, type PerfFields, type StallRecord } from "./recorder";

export const INPUT_TYPES = ["pointermove", "pointerdown", "wheel", "keydown", "click"] as const;

export type PerfContext = () => PerfFields;

interface EventTargetLike {
  addEventListener(type: string, fn: (e: { type: string; timeStamp: number }) => void, opts?: AddEventListenerOptions): void;
  removeEventListener(type: string, fn: (e: { type: string; timeStamp: number }) => void, opts?: EventListenerOptions): void;
}

export interface StallDeps {
  raf(cb: (t: number) => void): number;
  cancelRaf(id: number): void;
  input: EventTargetLike;
  visibility: EventTargetLike;
  isHidden(): boolean;
  context?: PerfContext;
  onStall(record: StallRecord): void;
  stallMs?: number;
  suspendMs?: number;
}

interface InputSeen {
  type: string;
  t: number;
  delay: number | null;
}

export interface StallMonitor {
  stop(): void;
}

function safeContext(context: PerfContext | undefined): PerfFields {
  if (!context) return {};
  try {
    return context();
  } catch {
    return { context_error: true };
  }
}

function inputFields(last: InputSeen | null, at: number): PerfFields {
  if (!last) return { input: null };
  return {
    input: last.type,
    input_ago_ms: Math.round(at - last.t),
    input_delay_ms: last.delay === null ? null : Math.round(last.delay),
  };
}

export function createStallMonitor(deps: StallDeps): StallMonitor {
  const stallMs = deps.stallMs ?? PERF_LIMITS.stallMs;
  const suspendMs = deps.suspendMs ?? 10_000;
  let prev: number | null = null;
  let lastInput: InputSeen | null = null;
  let pending: InputSeen | null = null;
  let rafId = 0;
  let stopped = false;

  const onInput = (e: { type: string; timeStamp: number }) => {
    const seen = { type: e.type, t: e.timeStamp, delay: null };
    lastInput = seen;
    if (!pending) pending = seen;
  };
  const onVisibility = () => {
    prev = null;
    pending = null;
  };

  const settleInput = (t: number) => {
    if (!pending) return;
    pending.delay = Math.max(0, t - pending.t);
    recordSample(`input:${pending.type}`, pending.delay, t);
    pending = null;
  };

  const reportStall = (gap: number, from: number, t: number) => {
    const marks = perfState.marks.between(from - PERF_LIMITS.markLookbackMs, t);
    const record: StallRecord = {
      kind: "frame_stall",
      ms: Math.round(gap),
      at_ms: Math.round(t),
      marks: marks.map((m) => (m.count > 1 ? `${m.kind}x${m.count}` : m.kind)).join(",") || null,
      ...inputFields(lastInput, t),
      ...safeContext(deps.context),
    };
    recordSample("frame_stall", gap, t);
    recordStall({ record, marks });
    deps.onStall(record);
  };

  const frame = (t: number) => {
    if (stopped) return;
    if (deps.isHidden()) {
      prev = null;
      pending = null;
    } else {
      const from = prev;
      settleInput(t);
      if (from !== null) {
        const gap = t - from;
        if (gap >= stallMs && gap < suspendMs) reportStall(gap, from, t);
      }
      prev = t;
    }
    rafId = deps.raf(frame);
  };

  const listenOpts = { capture: true, passive: true };
  for (const type of INPUT_TYPES) deps.input.addEventListener(type, onInput, listenOpts);
  deps.visibility.addEventListener("visibilitychange", onVisibility);
  rafId = deps.raf(frame);

  return {
    stop() {
      if (stopped) return;
      stopped = true;
      deps.cancelRaf(rafId);
      for (const type of INPUT_TYPES) deps.input.removeEventListener(type, onInput, { capture: true });
      deps.visibility.removeEventListener("visibilitychange", onVisibility);
    },
  };
}
