import { describe, expect, it } from "bun:test";
import type { Memory } from "$lib/protocol/generated/Memory";
import type { MemoryRow } from "$lib/protocol/generated/MemoryRow";
import { memoryView } from "./overviewMemory";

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
    status: "kept",
    evidenceDetail: null,
    proposedBy: null,
    fromContributor: null,
    used30d: null,
    lastUsed: null,
    scope: null,
    kind: null,
    ...over,
  };
}

function memory(entries: MemoryRow[], notSent = 0): Memory {
  return {
    repo: "acme/widgets",
    entries,
    notSent,
    counts: { waiting: 0, kept: 0, disabled: 0, rejected: 0 },
    waitingFromPr: 0,
  };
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
