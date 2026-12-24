import { describe, expect, it } from "bun:test";
import type { BrowserRuntimeMessage } from "$lib/protocol/generated/BrowserRuntimeMessage";
import type { AnchorUpdate } from "$lib/protocol/generated/AnchorUpdate";
import {
  anchorUpdates,
  markerItems,
  markersMessage,
  pageAnnotations,
  runtimeDocument,
  staleChanges,
  staleWriter,
} from "./browserMarkers";

const saved = (id: string, url: string, selector: string | null, stale = false) => ({ id, url, selector, stale });

const ledger = [
  saved("a1", "http://localhost:5173/ledger", "#total"),
  saved("b1", "http://localhost:5173/other", "#other"),
  saved("a2", "http://localhost:5173/ledger", null),
  saved("a3", "http://localhost:5173/ledger", "button.save", true),
];

describe("markers for a page", () => {
  it("number each note by its place in the page's Comments list", () => {
    expect(pageAnnotations(ledger, "http://localhost:5173/ledger").map((a) => a.id)).toEqual(["a1", "a2", "a3"]);
    expect(markerItems(ledger, "http://localhost:5173/ledger")).toEqual([
      { id: "a1", number: 1, locator: { selector: "#total", frame_chain: [], shadow_chain: [], fingerprint: "" } },
      { id: "a3", number: 3, locator: { selector: "button.save", frame_chain: [], shadow_chain: [], fingerprint: "" } },
    ]);
  });

  it("send no note text", () => {
    const withText = ledger.map((a) => ({ ...a, text: "Ship it" }));
    expect(JSON.stringify(markersMessage("4.2", markerItems(withText, "http://localhost:5173/ledger")))).not.toContain("Ship it");
  });

  it("carry the document they were sent for", () => {
    expect(markersMessage("4.2", [])).toEqual({ kind: "markers", v: 1, doc: "4.2", payload: { items: [] } });
    expect(runtimeDocument({ tab: 3, generation: 4, document: 2 })).toBe("3.4.2");
  });

  it("are empty for no page", () => {
    expect(markerItems(ledger, "  ")).toEqual([]);
  });
});

describe("anchor updates", () => {
  const update = (updates: unknown): BrowserRuntimeMessage =>
    ({ tab: 1, generation: 1, document: 1, message: { source: "page", body: { kind: "anchor_update", v: 1, doc: "1.1", payload: { updates } } } }) as BrowserRuntimeMessage;

  it("are read from an anchor_update only", () => {
    const anchors = [{ id: "a1", state: "resolved", rect: { left: 1, top: 2, width: 3, height: 4 } }];
    expect(anchorUpdates(update(anchors))).toEqual(anchors as never);
    const exit = { tab: 1, generation: 1, document: 1, message: { source: "page", body: { kind: "exit_annotate", v: 1, doc: "1.1", payload: {} } } } as BrowserRuntimeMessage;
    expect(anchorUpdates(exit)).toBeNull();
  });

  const marked = new Set(["a1", "a3", "b1"]);

  it("write only a change of whether the note still finds its element", () => {
    expect(
      staleChanges(ledger, [
        { id: "a1", state: "resolved", rect: null },
        { id: "a3", state: "resolved", rect: null },
        { id: "b1", state: "missing", rect: null },
        { id: "gone", state: "missing", rect: null },
      ], marked),
    ).toEqual([
      { id: "a3", fresh: true, newBox: null },
      { id: "b1", fresh: false, newBox: null },
    ]);
    expect(staleChanges(ledger, [{ id: "a1", state: "ambiguous", rect: null }], marked)).toEqual([{ id: "a1", fresh: false, newBox: null }]);
  });

  it("never write a note the page was not sent", () => {
    expect(staleChanges(ledger, [{ id: "b1", state: "missing", rect: null }], new Set(["a1"]))).toEqual([]);
  });

  const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

  it("ignore a page naming a foreign note", async () => {
    const written: AnchorUpdate[][] = [];
    const writer = staleWriter({ annotations: () => ledger, write: (u) => written.push(u), delayMs: 10 });
    writer.offer([{ id: "b1", state: "missing" }, { id: "a1", state: "missing" }], new Set(["a1", "a3"]));
    await sleep(30);
    expect(written).toEqual([[{ id: "a1", fresh: false, newBox: null }]]);
  });

  it("write at most once per interval, the last state winning", async () => {
    const written: AnchorUpdate[][] = [];
    let notes = ledger;
    const writer = staleWriter({ annotations: () => notes, write: (u) => written.push(u), delayMs: 100 });
    const ids = new Set(["a1", "a3"]);
    writer.offer([{ id: "a1", state: "missing" }], ids);
    writer.offer([{ id: "a1", state: "resolved" }, { id: "a3", state: "missing" }], ids);
    writer.offer([{ id: "a1", state: "ambiguous" }], ids);
    await sleep(10);
    expect(written).toEqual([[{ id: "a1", fresh: false, newBox: null }]]);
    notes = ledger.map((a) => (a.id === "a1" ? { ...a, stale: true } : a));
    writer.offer([{ id: "a1", state: "resolved" }], ids);
    await sleep(10);
    expect(written.length).toBe(1);
    await sleep(110);
    expect(written[1]).toEqual([{ id: "a1", fresh: true, newBox: null }]);
  });

  it("drop what is pending when cancelled", async () => {
    const written: AnchorUpdate[][] = [];
    const writer = staleWriter({ annotations: () => ledger, write: (u) => written.push(u), delayMs: 10 });
    writer.offer([{ id: "a1", state: "missing" }], new Set(["a1"]));
    writer.cancel();
    await sleep(30);
    expect(written).toEqual([]);
  });
});
