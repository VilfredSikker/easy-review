import { describe, expect, it } from "bun:test";
import { archFinding, ledgerMap } from "./archFixture";
import { docCounts, docState, findingLook, findingText, findingTitle, labelsOf, legendItems, pathList, staleDocs, stampText, upwardText } from "./archText";

describe("plain-map wording", () => {
  it("titles findings in the design's words", () => {
    expect(findingTitle("port_bypass", false)).toBe("Skips a declared port");
    expect(findingTitle("layering", false)).toBe("Layers");
    expect(findingTitle("unreferenced_folder", true)).toBe("Unreferenced folder, check first");
  });

  it("names a port bypass by labels, never raw ids", () => {
    const bypass = ledgerMap.findings.find((finding) => finding.kind === "port_bypass")!;
    expect(findingText(bypass, ledgerMap)).toBe("Mobile app reaches Stripe without going through payments, its declared port.");
    const plain = archFinding({ kind: "central_part", summary: "Reaches 4 of 6 other parts" });
    expect(findingText(plain, ledgerMap)).toBe("Reaches 4 of 6 other parts");
    expect(findingText({ ...bypass, port: null }, ledgerMap)).toBe(bypass.summary);
  });

  it("labels outside systems too", () => {
    expect(labelsOf(["mobile", "x-svc-stripe", "x-svc-postgres"], ledgerMap)).toEqual(["Mobile app", "Stripe", "Postgres"]);
    expect(labelsOf(["x-svc-gcp"], { ...ledgerMap, systems: [{ id: "x-svc-gcp", name: "Google Cloud" }] })).toEqual(["Google Cloud"]);
  });

  it("shows two paths and counts the rest", () => {
    expect(pathList(["a", "b", "c", "d"])).toEqual({ shown: ["a", "b"], more: 2 });
    expect(pathList(["a"])).toEqual({ shown: ["a"], more: 0 });
  });

  it("says how long ago a doc was stamped", () => {
    expect([stampText(0), stampText(1), stampText(41)]).toEqual(["stamped at the latest commit", "stamped 1 commit ago", "stamped 41 commits ago"]);
  });

  it("tells an upward call that breaks a rule from one that only points up", () => {
    expect(upwardText("breaks", "ledger-store", "API service")).toBe("ledger-store is in a lower layer than API service, so this reference points up.");
    expect(upwardText("points", "ledger-store", "API service")).toContain("The layers are inferred, so it breaks no rule.");
  });

  it("keys the plain map's legend to the upward calls it draws", () => {
    expect(legendItems("map").map((item) => item.text)).not.toContain("Goes up a layer");
    expect(legendItems("map", "breaks").map((item) => item.text)).toContain("Goes up a layer");
    expect(legendItems("map", "points").find((item) => item.text === "Points up a layer")?.color).toBe("var(--color-warning)");
  });

  it("explains upward calls in the PR, release and doc freshness legends too", () => {
    for (const lens of ["pr", "release", "docs"] as const) {
      expect(legendItems(lens).map((item) => item.text)).not.toContain("Goes up a layer");
      expect(legendItems(lens, "breaks").map((item) => item.text)).toContain("Goes up a layer");
      expect(legendItems(lens, "points").find((item) => item.text === "Points up a layer")?.color).toBe("var(--color-warning)");
    }
  });

  it("explains the port-bypass dashes the doc freshness lens still draws", () => {
    expect(legendItems("docs").find((item) => item.text === "Skips a declared port")?.mark).toBe("dash");
  });
});

describe("doc freshness", () => {
  it("counts parts by their doc's freshness", () => {
    expect(docCounts(ledgerMap.parts)).toEqual({ current: 2, aging: 1, out_of_date: 1, unknown: 0, none: 3 });
  });

  it("tells a doc whose freshness is unknown from a part with no doc", () => {
    expect([docState(null, null), docState("payments", null), docState("payments", "aging")]).toEqual(["none", "unknown", "aging"]);
  });

  it("lists the out-of-date docs once each", () => {
    const parts = [...ledgerMap.parts, { docId: "ledger-store", docFreshness: "out_of_date" as const }];
    expect(staleDocs(parts)).toEqual(["ledger-store"]);
    expect(staleDocs([{ docId: null, docFreshness: null }])).toEqual([]);
  });
});

describe("findings that name one call", () => {
  const up = (declared: boolean) =>
    archFinding({ kind: "layering", summary: "store imports api", edge: { from: "ledger-store", to: "api" }, parts: ["ledger-store", "api"], declared });

  it("names the ends of an upward call by label and says whether it breaks a rule", () => {
    expect(findingText(up(true), ledgerMap)).toBe("ledger-store is in a lower layer than API service, so this reference points up.");
    expect(findingText(up(false), ledgerMap)).toContain("The layers are inferred");
    expect(findingText(up(false), ledgerMap, true)).toBe(
      "ledger-store sits deeper inside than API service, so this import points back toward the entry. Folders inside a part have no declared layers, so it breaks no rule.",
    );
    expect(findingLook(up(true))).toEqual({ title: "Goes up a layer", tone: "error", strong: "text-error" });
    expect(findingLook(up(false))).toEqual({ title: "Points up a layer", tone: "warning", strong: "text-warning" });
  });

  it("keeps the whole-map layers finding and the other kinds as they were", () => {
    expect(findingLook(archFinding({ kind: "layering", summary: "The layers hold" }))).toEqual({ title: "Layers", tone: "info", strong: "text-fg" });
    expect(findingLook(archFinding({ kind: "port_bypass", summary: "x" })).strong).toBe("text-error");
    expect(findingLook(archFinding({ kind: "unreferenced_folder", summary: "x", checkFirst: true })).title).toBe(findingTitle("unreferenced_folder", true));
  });
});
