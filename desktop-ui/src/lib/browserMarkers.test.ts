import { describe, expect, it } from "bun:test";
import type { BrowserRuntimeMessage } from "$lib/protocol/generated/BrowserRuntimeMessage";
import { anchorUpdates, markerItems, markersMessage, pageAnnotations, staleChanges } from "./browserMarkers";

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
    expect(JSON.stringify(markersMessage(markerItems(withText, "http://localhost:5173/ledger")))).not.toContain("Ship it");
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

  it("write only a change of whether the note still finds its element", () => {
    expect(
      staleChanges(ledger, [
        { id: "a1", state: "resolved", rect: null },
        { id: "a3", state: "resolved", rect: null },
        { id: "b1", state: "missing", rect: null },
        { id: "gone", state: "missing", rect: null },
      ]),
    ).toEqual([
      { id: "a3", fresh: true, newBox: null },
      { id: "b1", fresh: false, newBox: null },
    ]);
    expect(staleChanges(ledger, [{ id: "a1", state: "ambiguous", rect: null }])).toEqual([{ id: "a1", fresh: false, newBox: null }]);
  });
});
