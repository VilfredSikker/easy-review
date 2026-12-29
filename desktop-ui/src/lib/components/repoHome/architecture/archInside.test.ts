import { describe, expect, it } from "bun:test";
import { canOpen, insideName, insideState, insideSummary, within } from "./archInside";
import { layoutMap } from "./archLayout";
import { insideLegend } from "./archText";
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

describe("findings inside a part", () => {
  const drawn = () => {
    const state = insideState(ledgerInside, ledgerMap);
    if (state.kind !== "drawn") throw new Error(state.kind);
    return state.view;
  };

  it("carries the part's findings, and none when the wire has none", () => {
    expect(drawn().findings.map((finding) => finding.kind)).toEqual(["port_bypass", "layering"]);
    const bare = insideState({ ...ledgerInside, findings: undefined }, ledgerMap);
    expect(bare.kind === "drawn" && bare.view.findings).toEqual([]);
  });

  it("draws a skipped port red and a call back toward the entry amber, even on a map with declared layers", () => {
    const view = drawn();
    const layout = layoutMap({ parts: view.parts, edges: view.edges, findings: view.findings, doors: view.doors, layersDeclared: true });
    const call = (from: string, to: string) => layout.calls.find((held) => held.from === from && held.to === to);
    expect(call("ledger-core/journal", "x-svc-postgres")).toMatchObject({ bypass: true, port: "ledger-store", upward: null });
    expect(call("ledger-core/periods", "ledger-core/posting")?.upward).toBe("points");
    expect(insideLegend(layout.calls).map((item) => item.text)).toEqual([
      "Outside this part, the way in and out",
      "Skips a declared port",
      "Points up a layer",
      "Imports, thicker for more references",
    ]);
    expect(insideLegend().map((item) => item.text)).toEqual(["Outside this part, the way in and out", "Imports, thicker for more references"]);
  });

  it("tells a call between two of the part's own folders from one through a door", () => {
    const view = drawn();
    expect(within(view, "ledger-core/periods", "ledger-core/posting")).toBe(true);
    expect(within(view, "payments", "ledger-core/posting")).toBe(false);
    expect(within(null, "ledger-core/periods", "ledger-core/posting")).toBe(false);
  });
});
