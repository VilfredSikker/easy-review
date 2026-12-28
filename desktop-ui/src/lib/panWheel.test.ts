import { describe, expect, it } from "bun:test";
import { bindPanWheel, type WheelTarget } from "./panWheel";

function target() {
  const added: AddEventListenerOptions[] = [];
  let removed = 0;
  const el: WheelTarget = {
    addEventListener: (_t, _fn, opts) => { added.push(opts); },
    removeEventListener: () => { removed++; },
  };
  return { el, added, removed: () => removed };
}

describe("bindPanWheel", () => {
  it("registers nothing while word wrap leaves nothing to pan", () => {
    const t = target();
    expect(bindPanWheel(t.el, false, () => {})).toBeUndefined();
    expect(t.added).toHaveLength(0);
  });

  it("registers a non-passive listener while panning, and removes it on cleanup", () => {
    const t = target();
    const cleanup = bindPanWheel(t.el, true, () => {});
    expect(t.added).toEqual([{ passive: false }]);
    cleanup?.();
    expect(t.removed()).toBe(1);
  });

  it("does nothing without an element", () => {
    expect(bindPanWheel(null, true, () => {})).toBeUndefined();
  });
});
