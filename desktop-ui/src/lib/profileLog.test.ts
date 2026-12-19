import { afterEach, beforeEach, describe, expect, it, spyOn } from "bun:test";
import { profileEnabled, profileLog, profileLogRateLimited, profileRequested } from "./profileLog";
import { perfState } from "./perf/recorder";
import { profileMark, profileSpan, profileStart, spanLogSink } from "./perf/span";
import { restoreProfileSwitch, useProfileSwitch } from "./perf/testSupport";

const env = import.meta.env as Record<string, unknown>;
const hadDev = "DEV" in env;
const realDev = env.DEV;

beforeEach(() => {
  env.DEV = "";
});

afterEach(() => {
  if (hadDev) env.DEV = realDev;
  else delete env.DEV;
  restoreProfileSwitch();
});

function kinds(): Record<string, number> {
  return Object.fromEntries(perfState.aggregator.summary(performance.now()).map((r) => [r.kind, r.count]));
}

describe("profile switch", () => {
  it("is off unless erProfilePoll is 1, and reads storage once", () => {
    const off = useProfileSwitch(null);
    expect(profileRequested()).toBe(false);
    profileLog("x", { a: 1 });
    profileLog("x", { a: 1 });
    expect(off.reads()).toBe(1);
    expect(kinds()).toEqual({});

    useProfileSwitch("0");
    expect(profileEnabled()).toBe(false);

    useProfileSwitch("1");
    expect(profileEnabled()).toBe(true);
  });

  it("disabled spans run the body and record nothing", () => {
    useProfileSwitch(null);
    expect(profileSpan("calc", () => 42)).toBe(42);
    expect(profileStart("calc")).toBeNull();
    profileMark("m");
    expect(kinds()).toEqual({});
  });
});

describe("profile log when enabled", () => {
  it("aggregates a numeric ms field as the duration", () => {
    useProfileSwitch("1");
    const info = spyOn(console, "info").mockImplementation(() => {});
    profileLog("write_painted", { ms: 12 });
    profileLog("write_painted", { ms: 30 });
    const row = perfState.aggregator.summary(performance.now())[0];
    expect(row).toMatchObject({ kind: "write_painted", count: 2, timed: 2, total_ms: 42, max_ms: 30 });
    expect(info).toHaveBeenCalledTimes(2);
    info.mockRestore();
  });

  it("rate limits console lines but still counts every call", () => {
    useProfileSwitch("1");
    const info = spyOn(console, "info").mockImplementation(() => {});
    for (let i = 0; i < 8; i += 1) profileLogRateLimited("noisy", { i }, 3);
    expect(info).toHaveBeenCalledTimes(3);
    expect(kinds()).toEqual({ noisy: 8 });
    info.mockRestore();
  });

  it("spans record durations and log the slow ones", () => {
    useProfileSwitch("1");
    const lines: Record<string, unknown>[] = [];
    const prev = spanLogSink.log;
    spanLogSink.log = (line) => lines.push(line);
    expect(profileSpan("fast", () => "ok")).toBe("ok");
    const end = profileStart("slow");
    const until = performance.now() + 20;
    while (performance.now() < until);
    expect(end?.({ rows: 5 })).toBeGreaterThanOrEqual(20);
    expect(end?.()).toBe(0);
    expect(() => profileSpan("throws", () => { throw new Error("x"); })).toThrow("x");
    profileMark("tick");
    spanLogSink.log = prev;
    expect(kinds()).toEqual({ fast: 1, slow: 1, throws: 1, tick: 1 });
    expect(lines).toHaveLength(1);
    expect(lines[0]).toMatchObject({ event: "slow_span", kind: "slow", rows: 5 });
  });
});
