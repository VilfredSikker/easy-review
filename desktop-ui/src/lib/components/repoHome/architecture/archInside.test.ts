import { describe, expect, it } from "bun:test";
import { canOpen, insideName, insideState, insideSummary } from "./archInside";
import { ledgerInside, ledgerMap } from "./archFixture";

describe("insideState", () => {
  it("names the doors by the map and counts the folders and files of the part", () => {
    const state = insideState(ledgerInside, ledgerMap);
    if (state.kind !== "drawn") throw new Error(state.kind);
    expect(state.view.label).toBe("ledger-core");
    expect(state.view.parts.find((part) => part.id === "api")?.label).toBe("API service");
    expect([state.view.folders, state.view.files]).toEqual([5, 1]);
    expect(insideSummary(state.view)).toBe("5 folders and 1 file, by how they import each other");
    expect(insideName("x-svc-postgres", state.view, ledgerMap)).toBe("Postgres");
    expect(insideName("ledger-core/posting", state.view, ledgerMap)).toBe("posting");
  });

  it("waits, fails or has nothing to draw", () => {
    expect(insideState(null, ledgerMap)).toEqual({ kind: "loading" });
    expect(insideState({ ...ledgerInside, error: "gone" }, ledgerMap)).toEqual({ kind: "failed", text: "gone" });
    expect(insideState({ ...ledgerInside, parts: ledgerInside.parts.filter((part) => ledgerInside.doors.includes(part.id)) }, ledgerMap)).toEqual({ kind: "empty" });
  });

  it("opens only a part with more than one file", () => {
    expect(canOpen({ files: 140 })).toBe(true);
    expect(canOpen({ files: 1 })).toBe(false);
    expect(canOpen(null)).toBe(false);
  });
});
