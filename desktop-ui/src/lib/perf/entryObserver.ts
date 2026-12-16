import { PERF_LIMITS, recordSample, type PerfFields } from "./recorder";

export const OBSERVED_ENTRY_TYPES = ["event", "long-animation-frame", "longtask"] as const;

export interface EntryLike {
  entryType: string;
  name: string;
  startTime: number;
  duration: number;
  processingStart?: number;
  processingEnd?: number;
  scripts?: ReadonlyArray<{ invoker?: string; sourceURL?: string; duration?: number }>;
}

interface ObserverLike {
  observe(opts: { type: string; buffered?: boolean; durationThreshold?: number }): void;
  disconnect(): void;
}

export interface ObserverCtor {
  new (cb: (list: { getEntries(): EntryLike[] }) => void): ObserverLike;
  supportedEntryTypes?: readonly string[];
}

export function supportedEntryTypes(ctor: ObserverCtor | undefined): string[] {
  const supported = ctor?.supportedEntryTypes ?? [];
  return OBSERVED_ENTRY_TYPES.filter((t) => supported.includes(t));
}

function entryKind(e: EntryLike): string {
  if (e.entryType === "event") return `event:${e.name}`;
  return e.entryType;
}

function topScripts(e: EntryLike): string | null {
  if (!e.scripts?.length) return null;
  return [...e.scripts]
    .sort((a, b) => (b.duration ?? 0) - (a.duration ?? 0))
    .slice(0, 3)
    .map((s) => `${s.invoker ?? "?"}@${s.sourceURL ?? "?"}:${Math.round(s.duration ?? 0)}`)
    .join(" | ");
}

export function entryRecord(e: EntryLike): PerfFields {
  const fields: PerfFields = {
    kind: entryKind(e),
    ms: Math.round(e.duration),
    at_ms: Math.round(e.startTime),
  };
  if (e.processingStart !== undefined) {
    fields.input_delay_ms = Math.round(e.processingStart - e.startTime);
  }
  if (e.processingStart !== undefined && e.processingEnd !== undefined) {
    fields.handler_ms = Math.round(e.processingEnd - e.processingStart);
  }
  const scripts = topScripts(e);
  if (scripts) fields.scripts = scripts;
  return fields;
}

export function observeEntries(
  ctor: ObserverCtor | undefined,
  onSlow: (fields: PerfFields) => void,
): { types: string[]; stop(): void } {
  const types = supportedEntryTypes(ctor);
  if (!ctor || types.length === 0) return { types, stop: () => {} };
  const observer = new ctor((list) => {
    for (const e of list.getEntries()) {
      recordSample(entryKind(e), e.duration, e.startTime + e.duration);
      if (e.duration >= PERF_LIMITS.stallMs) onSlow(entryRecord(e));
    }
  });
  for (const type of types) {
    observer.observe(type === "event" ? { type, durationThreshold: 16 } : { type });
  }
  return { types, stop: () => observer.disconnect() };
}
