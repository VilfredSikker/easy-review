import { describe, expect, it } from "bun:test";
import type { BrowserRuntimeMessage } from "$lib/protocol/generated/BrowserRuntimeMessage";
import type { RuntimeMessage } from "$lib/protocol/generated/RuntimeMessage";
import { acceptsRuntimeMessage, readyDocument, runtimeRecord } from "./browserRuntime";

const message = (runtime: RuntimeMessage, tab = 7, generation = 3, document = 2): BrowserRuntimeMessage => ({
  tab,
  generation,
  document,
  message: runtime,
});

const off: RuntimeMessage = { source: "page", body: { kind: "exit_annotate", v: 1, doc: "3.2", payload: {} } };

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
    const ready = message({
      source: "page",
      body: { kind: "ready", v: 1, doc: "3.2", payload: { href: "http://localhost:5173/" } },
    });
    expect(runtimeRecord(ready)).toEqual({ __er_ready: true, __er_document: "2", href: "http://localhost:5173/" });
    const hello = message({
      source: "page",
      body: { kind: "hello", v: 1, doc: "", payload: { href: "http://localhost:5173/" } },
    });
    expect(runtimeRecord(hello)).toEqual({ __er_ready: true, __er_document: "2", href: "http://localhost:5173/" });
  });

  it("asks annotation to end on exit_annotate", () => {
    expect(runtimeRecord(message(off))).toEqual({ __er_annotate_off: true });
  });

  it("hands on no page message the handlers do not read yet", () => {
    const region = message({
      source: "page",
      body: {
        kind: "region_select",
        v: 1,
        doc: "3.2",
        payload: { rect: { left: 0, top: 0, width: 1, height: 1 }, limitation: null },
      },
    });
    expect(runtimeRecord(region)).toBeNull();
    const select = message({
      source: "page",
      body: {
        kind: "select",
        v: 1,
        doc: "3.2",
        payload: {
          target: {
            locator: { selector: "button.save", frame_chain: [], shadow_chain: [], fingerprint: "button||Save" },
            description: "button: Save",
            rect: { left: 1, top: 2, width: 3, height: 4 },
            dom_context: null,
          },
        },
      },
    });
    expect(runtimeRecord(select)).toBeNull();
  });
});

describe("a page's ready", () => {
  const hello = (document: number, generation = 3, tab = 7) =>
    message({ source: "page", body: { kind: "hello", v: 1, doc: "", payload: { href: "http://localhost:5173/" } } }, tab, generation, document);
  const ready = (document: number) =>
    message({ source: "page", body: { kind: "ready", v: 1, doc: "3.2", payload: { href: "http://localhost:5173/" } } }, 7, 3, document);

  it("names one document however many times the page says it", () => {
    expect(readyDocument(hello(2))).toBe(readyDocument(ready(2)));
    expect(readyDocument(hello(2))).not.toBe(readyDocument(hello(3)));
    expect(readyDocument(hello(2))).not.toBe(readyDocument(hello(2, 4)));
    expect(readyDocument(hello(2))).not.toBe(readyDocument(hello(2, 3, 8)));
  });

  it("is not named by other messages", () => {
    expect(readyDocument(message(off))).toBeNull();
  });

  it("no longer turns a composer submit into a save", () => {
    const forged = message({
      source: "page",
      body: { kind: "legacy_composer_submit", v: 1, doc: "3.2", payload: { text: "Ship it" } },
    } as unknown as RuntimeMessage);
    expect(runtimeRecord(forged)).toBeNull();
  });
});
