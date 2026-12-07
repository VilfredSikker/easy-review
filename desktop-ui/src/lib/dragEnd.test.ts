import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { bindDragEnd } from "./dragEnd";

describe("bindDragEnd", () => {
  it("ends the drag on mouseup, pointercancel and blur", () => {
    const target = new EventTarget();
    let ended = 0;
    bindDragEnd(target, () => ended++);
    for (const type of ["mouseup", "pointercancel", "blur"]) target.dispatchEvent(new Event(type));
    expect(ended).toBe(3);
  });

  it("stops listening once unbound", () => {
    const target = new EventTarget();
    let ended = 0;
    const unbind = bindDragEnd(target, () => ended++);
    unbind();
    for (const type of ["mouseup", "pointercancel", "blur"]) target.dispatchEvent(new Event(type));
    expect(ended).toBe(0);
  });

  it("FlatDiffView finishes the drag through bindDragEnd on window", () => {
    const src = readFileSync(new URL("./components/FlatDiffView.svelte", import.meta.url), "utf8");
    expect(src).toMatch(/bindDragEnd\(window, onUp\)/);
    expect(src).not.toMatch(/addEventListener\("mouseup"/);
  });
});
