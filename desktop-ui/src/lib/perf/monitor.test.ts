import { afterEach, describe, expect, it, spyOn } from "bun:test";
import type { ObserverCtor } from "./entryObserver";
import { runPerfToggle, startPerfMonitor, togglePerfLog, type PerfEnv, type PerfHook } from "./monitor";
import { recordMark } from "./recorder";
import { formatTable } from "./summary";
import { FakeFrames, FakeTarget, restoreProfileSwitch, useProfileSwitch } from "./testSupport";

afterEach(restoreProfileSwitch);

function fakeEnv() {
  const frames = new FakeFrames();
  const input = new FakeTarget();
  const visibility = new FakeTarget();
  const intervals: Array<() => void> = [];
  let cleared = 0;
  let observersBuilt = 0;
  const fileLines: string[] = [];
  class CountingObserver {
    static supportedEntryTypes = ["event"];
    constructor() {
      observersBuilt += 1;
    }
    observe() {}
    disconnect() {}
  }
  const host: Record<string, unknown> = {};
  const env: PerfEnv = {
    now: () => 1000,
    raf: frames.raf,
    cancelRaf: frames.cancelRaf,
    setInterval: (fn) => intervals.push(fn),
    clearInterval: () => {
      cleared += 1;
    },
    input,
    visibility,
    isHidden: () => false,
    observer: CountingObserver as unknown as ObserverCtor,
    fileLog: (line) => fileLines.push(line),
    reload: () => {},
    hookHost: host,
  };
  return {
    env,
    frames,
    input,
    visibility,
    intervals,
    fileLines,
    hook: () => host.__erPerf as PerfHook,
    cleared: () => cleared,
    observersBuilt: () => observersBuilt,
  };
}

describe("togglePerfLog", () => {
  it("enables a disabled hook, disables an enabled one, and ignores a missing hook", () => {
    const calls: string[] = [];
    const hook = (enabled: boolean) =>
      ({ enabled, enable: () => (calls.push("enable"), true), disable: () => (calls.push("disable"), true) }) as unknown as PerfHook;
    expect(togglePerfLog(hook(false))).toBe(true);
    expect(togglePerfLog(hook(true))).toBe(true);
    expect(togglePerfLog(undefined)).toBe(false);
    expect(calls).toEqual(["enable", "disable"]);
  });
});

describe("runPerfToggle", () => {
  it("toggles the hook and reports a failed switch", () => {
    const calls: string[] = [];
    const fake = (enabled: boolean, ok: boolean) =>
      ({ enabled, enable: () => (calls.push("enable"), ok), disable: () => (calls.push("disable"), ok) }) as unknown as PerfHook;
    const failures: string[] = [];
    runPerfToggle(fake(false, true), (m) => failures.push(m));
    runPerfToggle(fake(true, true), (m) => failures.push(m));
    expect(calls).toEqual(["enable", "disable"]);
    expect(failures).toEqual([]);
    runPerfToggle(fake(false, false), (m) => failures.push(m));
    expect(failures).toEqual(["Performance log could not be switched"]);
  });
});

describe("perf monitor", () => {
  it("does not reload when the switch cannot be stored", () => {
    useProfileSwitch(null);
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      value: {
        getItem: () => null,
        setItem: () => {
          throw new Error("denied");
        },
      },
    });
    const f = fakeEnv();
    let reloads = 0;
    f.env.reload = () => {
      reloads += 1;
    };
    startPerfMonitor({}, f.env)();
    expect(f.hook().enable()).toBe(false);
    expect(f.hook().disable()).toBe(false);
    expect(reloads).toBe(0);
  });

  it("registers nothing when the profiler is off", () => {
    useProfileSwitch(null);
    const f = fakeEnv();
    startPerfMonitor({}, f.env)();
    expect(f.frames.scheduled).toBe(0);
    expect(f.input.listeners.size).toBe(0);
    expect(f.visibility.listeners.size).toBe(0);
    expect(f.intervals).toHaveLength(0);
    expect(f.observersBuilt()).toBe(0);
    expect(f.fileLines).toEqual([]);
    expect(f.hook().enabled).toBe(false);
    expect(f.hook().dump()).toEqual({ enabled: false });
  });

  it("starts the frame loop, listeners, observer and summary timer when on, and stops them", () => {
    useProfileSwitch("1");
    const f = fakeEnv();
    const stop = startPerfMonitor({}, f.env);
    expect(f.frames.scheduled).toBe(1);
    expect(f.input.listeners.size).toBeGreaterThan(0);
    expect(f.intervals).toHaveLength(1);
    expect(f.observersBuilt()).toBe(1);
    expect(f.fileLines[0]).toStartWith("[er-perf] started ");
    stop();
    expect(f.frames.cancelled).toBe(1);
    expect(f.input.listeners.size).toBe(0);
    expect(f.cleared()).toBe(1);
  });

  it("dumps the window as JSON and writes the periodic summary to the log file", () => {
    useProfileSwitch("1");
    const info = spyOn(console, "info").mockImplementation(() => {});
    const f = fakeEnv();
    const stop = startPerfMonitor({}, f.env);
    recordMark("pageview_rebuild", 12, 990);
    recordMark("pageview_rebuild", 4, 995);
    const dump = f.hook().dump();
    expect(dump).toMatchObject({
      observers: ["raf", "event"],
      kinds: [{ kind: "pageview_rebuild", count: 2, total_ms: 16, max_ms: 12 }],
    });
    expect(JSON.parse(f.hook().json()).kinds[0].kind).toBe("pageview_rebuild");
    f.intervals[0]();
    expect(f.fileLines.at(-1)).toStartWith('[er-perf] summary {"window_ms":60000,"kinds":[{"kind":"pageview_rebuild"');
    stop();
    info.mockRestore();
  });
});

describe("summary table", () => {
  it("aligns columns", () => {
    const text = formatTable([
      { kind: "a", count: 1, timed: 1, total_ms: 2, max_ms: 2, p95_ms: 2 },
      { kind: "longer_kind", count: 120, timed: 0, total_ms: 0, max_ms: 0, p95_ms: 0 },
    ]);
    expect(text.split("\n")).toEqual([
      "kind         count  timed  total_ms  max_ms  p95_ms",
      "a                1      1         2       2       2",
      "longer_kind    120      0         0       0       0",
    ]);
  });
});
