import { info as pluginLogInfo } from "@tauri-apps/plugin-log";
import { profileRequested, refreshProfileSwitch, setProfileSwitch } from "$lib/profileLog";
import { observeEntries, type ObserverCtor } from "./entryObserver";
import { PERF_LIMITS, perfState, resetPerfState, type PerfFields } from "./recorder";
import { spanLogSink } from "./span";
import { createStallMonitor, type PerfContext } from "./stallMonitor";
import { buildDump, formatTable, type PerfDump } from "./summary";

type Listener = (e: { type: string; timeStamp: number }) => void;

export interface PerfEnv {
  now(): number;
  raf(cb: (t: number) => void): number;
  cancelRaf(id: number): void;
  setInterval(fn: () => void, ms: number): unknown;
  clearInterval(id: unknown): void;
  input: {
    addEventListener(type: string, fn: Listener, opts?: AddEventListenerOptions): void;
    removeEventListener(type: string, fn: Listener, opts?: EventListenerOptions): void;
  };
  visibility: PerfEnv["input"];
  isHidden(): boolean;
  observer: ObserverCtor | undefined;
  fileLog(line: string): void;
  reload(): void;
  hookHost: Record<string, unknown>;
}

export interface PerfHook {
  enabled: boolean;
  enable(): boolean;
  disable(): boolean;
  dump(): PerfDump | { enabled: false };
  json(): string;
  print(): void;
  reset(): void;
}

export function togglePerfLog(hook: PerfHook | undefined): boolean {
  if (!hook) return false;
  return hook.enabled ? hook.disable() : hook.enable();
}

export function runPerfToggle(hook: PerfHook | undefined, onFail: (message: string) => void): void {
  if (!togglePerfLog(hook)) onFail("Performance log could not be switched");
}

export function windowPerfHook(): PerfHook | undefined {
  return (window as unknown as { __erPerf?: PerfHook }).__erPerf;
}

function browserEnv(): PerfEnv {
  return {
    now: () => performance.now(),
    raf: (cb) => requestAnimationFrame(cb),
    cancelRaf: (id) => cancelAnimationFrame(id),
    setInterval: (fn, ms) => setInterval(fn, ms),
    clearInterval: (id) => clearInterval(id as ReturnType<typeof setInterval>),
    input: window as unknown as PerfEnv["input"],
    visibility: document as unknown as PerfEnv["input"],
    isHidden: () => document.visibilityState === "hidden",
    observer: globalThis.PerformanceObserver as unknown as ObserverCtor | undefined,
    fileLog: (line) => {
      pluginLogInfo(line).catch(() => {});
    },
    reload: () => location.reload(),
    hookHost: window as unknown as Record<string, unknown>,
  };
}

function emitter(env: PerfEnv) {
  return (event: string, fields: PerfFields, perSec: number) => {
    console.info("[er-perf]", event, fields);
    if (perfState.limiter.allow(`file:${event}`, perSec)) {
      env.fileLog(`[er-perf] ${event} ${JSON.stringify(fields)}`);
    }
  };
}

function printSummary(env: PerfEnv, observers: string[], toFile: boolean): void {
  const dump = buildDump(env.now(), observers);
  if (dump.kinds.length === 0) return;
  console.info(`[er-perf] summary, last ${dump.window_ms / 1000}s\n${formatTable(dump.kinds)}`);
  if (toFile) env.fileLog(`[er-perf] summary ${JSON.stringify({ window_ms: dump.window_ms, kinds: dump.kinds })}`);
}

function installHook(env: PerfEnv, enabled: boolean, observers: () => string[]): PerfHook {
  const toggle = (on: boolean) => {
    if (!setProfileSwitch(on)) return false;
    refreshProfileSwitch();
    env.reload();
    return true;
  };
  const dump = () => (enabled ? buildDump(env.now(), observers()) : ({ enabled: false } as const));
  const hook: PerfHook = {
    enabled,
    enable: () => toggle(true),
    disable: () => toggle(false),
    dump,
    json: () => JSON.stringify(dump(), null, 1),
    print: () => printSummary(env, observers(), false),
    reset: () => resetPerfState(),
  };
  env.hookHost.__erPerf = hook;
  return hook;
}

export function startPerfMonitor(
  options: { context?: PerfContext } = {},
  env: PerfEnv = browserEnv(),
): () => void {
  if (!profileRequested()) {
    installHook(env, false, () => []);
    return () => {};
  }
  const emit = emitter(env);
  spanLogSink.log = (line) => emit("slow_span", line, 5);
  const stalls = createStallMonitor({
    raf: env.raf,
    cancelRaf: env.cancelRaf,
    input: env.input,
    visibility: env.visibility,
    isHidden: env.isHidden,
    context: options.context,
    onStall: (record) => emit("stall", record, 4),
  });
  const entries = observeEntries(env.observer, (fields) => emit("slow_entry", fields, 4));
  const observers = ["raf", ...entries.types];
  const timer = env.setInterval(() => printSummary(env, observers, true), PERF_LIMITS.summaryEveryMs);
  installHook(env, true, () => observers);
  env.fileLog(`[er-perf] started ${JSON.stringify({ observers, stall_ms: PERF_LIMITS.stallMs })}`);
  return () => {
    stalls.stop();
    entries.stop();
    env.clearInterval(timer);
  };
}
