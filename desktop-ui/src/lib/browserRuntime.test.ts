import { describe, expect, it } from "bun:test";
import type { BrowserRuntimeMessage } from "$lib/protocol/generated/BrowserRuntimeMessage";
import type { RuntimeMessage } from "$lib/protocol/generated/RuntimeMessage";
import { acceptsRuntimeMessage, runtimeRecord } from "./browserRuntime";

const message = (runtime: RuntimeMessage, tab = 7, generation = 3, document = 2): BrowserRuntimeMessage => ({
  tab,
  generation,
  document,
  message: runtime,
});

const off: RuntimeMessage = { source: "frame", body: { kind: "annotate_off" } };

describe("the browser runtime listener", () => {
  it("ignores other tabs and old generations", () => {
    expect(acceptsRuntimeMessage(message(off), 7, 3)).toBe(true);
    expect(acceptsRuntimeMessage(message(off, 8), 7, 3)).toBe(false);
    expect(acceptsRuntimeMessage(message(off, 7, 2), 7, 3)).toBe(false);
    expect(acceptsRuntimeMessage(message(off), null, 3)).toBe(false);
  });

  it("takes a generation newer than the view has seen", () => {
    expect(acceptsRuntimeMessage(message(off, 7, 4), 7, 3)).toBe(true);
  });
});

describe("a runtime message for the page handlers", () => {
  it("names the backend's document on ready", () => {
    const ready = message({ source: "frame", body: { kind: "ready", href: "http://localhost:5173/" } });
    expect(runtimeRecord(ready)).toEqual({ __er_ready: true, __er_document: "2", href: "http://localhost:5173/" });
    const hello = message({
      source: "page",
      body: { kind: "hello", v: 1, doc: "", payload: { href: "http://localhost:5173/" } },
    });
    expect(runtimeRecord(hello)).toEqual({ __er_ready: true, __er_document: "2", href: "http://localhost:5173/" });
  });

  it("reads a click's rect and its DOM context", () => {
    const click = message({
      source: "frame",
      body: {
        kind: "click",
        target: {
          selector: "button.save",
          rect: { left: 1, top: 2, width: 3, height: 4 },
          element_context: "button: Save",
          dom_context_json: '{"summary":"button: Save"}',
        },
      },
    });
    expect(runtimeRecord(click)).toEqual({
      __er_annotate: true,
      x: 1,
      y: 2,
      w: 3,
      h: 4,
      selector: "button.save",
      element_context: "button: Save",
      dom_context: { summary: "button: Save" },
    });
  });

  it("drops a DOM context that is not an object", () => {
    const hover = message({
      source: "frame",
      body: {
        kind: "hover",
        target: { selector: null, rect: null, element_context: null, dom_context_json: '"text"' },
      },
    });
    expect(runtimeRecord(hover)?.dom_context).toBeNull();
  });

  it("spells shortcuts the way the handlers read them", () => {
    const cycle = message({ source: "frame", body: { kind: "shortcut", shortcut: "browser_cycle" } });
    expect(runtimeRecord(cycle)).toEqual({ __er_shortcut: "browser-cycle" });
  });

  it("hands on no page message the handlers do not read yet", () => {
    const select = message({
      source: "page",
      body: {
        kind: "region_select",
        v: 1,
        doc: "3.2",
        payload: { rect: { left: 0, top: 0, width: 1, height: 1 }, limitation: null },
      },
    });
    expect(runtimeRecord(select)).toBeNull();
  });
});
