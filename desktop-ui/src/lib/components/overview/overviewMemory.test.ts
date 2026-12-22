import { describe, expect, it } from "bun:test";
import type { Memory } from "$lib/protocol/generated/Memory";
import type { MemoryRow } from "$lib/protocol/generated/MemoryRow";
import { memoryEdit, memoryView } from "./overviewMemory";

function row(over: Partial<MemoryRow> = {}): MemoryRow {
  return {
    id: "m-1",
    text: "Prefer early returns",
    source: "user",
    enabled: true,
    edited: false,
    sent: true,
    updatedAt: "2026-12-19T10:00:00Z",
    evidence: 0,
    ...over,
  };
}

function memory(entries: MemoryRow[], notSent = 0): Memory {
  return { repo: "acme/widgets", entries, notSent };
}

describe("memoryView", () => {
  it("names each entry's source and marks what the prompt leaves out", () => {
    const view = memoryView(
      memory(
        [
          row(),
          row({ id: "l", source: "learned", enabled: false, sent: false }),
          row({ id: "s", source: "setup", edited: true, sent: false }),
          row({ id: "agent-1", source: "agent", enabled: false, sent: false }),
          row({ id: "agent-2", source: "agent", edited: true }),
        ],
        1,
      ),
    );
    expect(view?.notSent).toBe(1);
    expect(view?.entries.map((entry) => [entry.source, entry.state?.label ?? null])).toEqual([
      ["You", null],
      ["Learned", "Off"],
      ["Edited", "Over the cap"],
      ["Agent", "Off"],
      ["Edited", null],
    ]);
  });

  it("reads nothing before the resource arrives", () => {
    expect(memoryView(null)).toBeNull();
  });
});

describe("memoryEdit", () => {
  it("accepts each edit with its fields and trims the text", () => {
    expect(memoryEdit({ kind: "add", text: "  keep  " })).toEqual({ kind: "add", text: "keep" });
    expect(memoryEdit({ kind: "edit", id: "m-1", text: "x" })).toEqual({ kind: "edit", id: "m-1", text: "x" });
    expect(memoryEdit({ kind: "set_enabled", id: "m-1", enabled: false })).toEqual({
      kind: "set_enabled",
      id: "m-1",
      enabled: false,
    });
    expect(memoryEdit({ kind: "delete", id: "m-1" })).toEqual({ kind: "delete", id: "m-1" });
  });

  it("refuses an edit with missing or empty fields", () => {
    expect(memoryEdit({ kind: "add", text: "   " })).toBeNull();
    expect(memoryEdit({ kind: "edit", text: "x" })).toBeNull();
    expect(memoryEdit({ kind: "set_enabled", id: "m-1" })).toBeNull();
    expect(memoryEdit({ kind: "forget" })).toBeNull();
    expect(memoryEdit(null)).toBeNull();
  });
});
