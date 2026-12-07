import { describe, expect, it } from "bun:test";
import { observeEntries, supportedEntryTypes, type EntryLike, type ObserverCtor } from "./entryObserver";
import { perfState, recordMark, resetPerfState, type PerfFields, type StallRecord } from "./recorder";
import { createStallMonitor, INPUT_TYPES } from "./stallMonitor";
import { FakeFrames, FakeTarget } from "./testSupport";

function setup(hidden = { value: false }) {
  resetPerfState();
  const frames = new FakeFrames();
  const input = new FakeTarget();
  const visibility = new FakeTarget();
  const stalls: StallRecord[] = [];
  const monitor = createStallMonitor({
    raf: frames.raf,
    cancelRaf: frames.cancelRaf,
    input,
    visibility,
    isHidden: () => hidden.value,
    context: () => ({ main_view: "diff" }),
    onStall: (r) => stalls.push(r),
  });
  return { frames, input, visibility, stalls, monitor };
}

describe("stall monitor", () => {
  it("reports a frame gap over the threshold with recent marks, input and context", () => {
    const { frames, input, stalls } = setup();
    frames.tick(1000);
    frames.tick(1016);
    input.fire("wheel", 1020);
    recordMark("highlight_apply", 30, 1030);
    recordMark("highlight_apply", 30, 1060);
    recordMark("old_mark", null, 500);
    frames.tick(1136);
    expect(stalls).toHaveLength(1);
    expect(stalls[0]).toMatchObject({
      kind: "frame_stall",
      ms: 120,
      marks: "highlight_applyx2",
      input: "wheel",
      input_delay_ms: 116,
      main_view: "diff",
    });
    expect(perfState.stalls).toHaveLength(1);
  });

  it("records input-to-frame delay per input type", () => {
    const { frames, input } = setup();
    frames.tick(0);
    input.fire("pointermove", 5);
    input.fire("pointermove", 9);
    frames.tick(16);
    const row = perfState.aggregator.summary(20).find((r) => r.kind === "input:pointermove");
    expect(row).toMatchObject({ count: 1, max_ms: 11 });
  });

  it("ignores gaps under the threshold, while hidden, and across a suspend", () => {
    const hidden = { value: false };
    const { frames, visibility, stalls } = setup(hidden);
    frames.tick(0);
    frames.tick(40);
    hidden.value = true;
    frames.tick(5000);
    hidden.value = false;
    frames.tick(9000);
    visibility.fire("visibilitychange", 9001);
    frames.tick(9500);
    frames.tick(30_000);
    expect(stalls).toEqual([]);
  });

  it("stop cancels the frame loop and removes every listener", () => {
    const { frames, input, visibility, monitor } = setup();
    expect([...input.listeners.keys()]).toEqual([...INPUT_TYPES]);
    monitor.stop();
    expect(frames.cancelled).toBe(1);
    expect(input.listeners.size).toBe(0);
    expect(visibility.listeners.size).toBe(0);
  });
});

describe("entry observer", () => {
  it("observes only the entry types the engine supports", () => {
    expect(supportedEntryTypes(undefined)).toEqual([]);
    const webkitLike = { supportedEntryTypes: ["mark", "measure", "paint"] } as unknown as ObserverCtor;
    expect(observeEntries(webkitLike, () => {}).types).toEqual([]);
  });

  it("records every entry and reports the slow ones with input delay and scripts", () => {
    resetPerfState();
    let deliver: (entries: EntryLike[]) => void = () => {};
    const observed: string[] = [];
    class FakeObserver {
      static supportedEntryTypes = ["event", "long-animation-frame", "paint"];
      constructor(cb: (list: { getEntries(): EntryLike[] }) => void) {
        deliver = (entries) => cb({ getEntries: () => entries });
      }
      observe(opts: { type: string }) {
        observed.push(opts.type);
      }
      disconnect() {}
    }
    const slow: PerfFields[] = [];
    const handle = observeEntries(FakeObserver, (f) => slow.push(f));
    expect(observed).toEqual(["event", "long-animation-frame"]);
    deliver([
      { entryType: "event", name: "click", startTime: 100, duration: 24, processingStart: 104, processingEnd: 110 },
      { entryType: "event", name: "pointerdown", startTime: 200, duration: 80, processingStart: 230, processingEnd: 270 },
      {
        entryType: "long-animation-frame",
        name: "long-animation-frame",
        startTime: 300,
        duration: 120,
        scripts: [{ invoker: "onscroll", sourceURL: "app.js", duration: 90 }],
      },
    ]);
    expect(slow).toEqual([
      { kind: "event:pointerdown", ms: 80, at_ms: 200, input_delay_ms: 30, handler_ms: 40 },
      { kind: "long-animation-frame", ms: 120, at_ms: 300, scripts: "onscroll@app.js:90" },
    ]);
    expect(perfState.aggregator.summary(500).map((r) => r.kind).sort()).toEqual([
      "event:click",
      "event:pointerdown",
      "long-animation-frame",
    ]);
    handle.stop();
  });
});
