import { describe, expect, it } from "bun:test";
import type { PageView, TourView } from "$lib/pageTypes";
import { diffSourceOf, isSpikeRoute, keptPages, pageViewFor, parseTab, prPageOf, prTabState, tourDrawable, visitKey } from "./prTab";

const ledger = (mode: PageView["mode"], scope: TourView["scope"] = "branch") =>
  ({ mode, branch: "ledger", tour: { scope } }) as unknown as PageView;

describe("the spike's page routes", () => {
  it("names the page of each review route and nothing else", () => {
    expect(prPageOf("/spike/pr/[tab]/(review)/tour")).toBe("tour");
    expect(prPageOf("/spike/pr/[tab]/(review)/diff")).toBe("diff");
    expect(prPageOf("/spike/pr/[tab]")).toBeNull();
    expect(prPageOf("/")).toBeNull();
    expect(prPageOf(null)).toBeNull();
  });

  it("counts the bare tab route as the spike's, so the root layout leaves the app out", () => {
    expect(isSpikeRoute("/spike/pr/[tab]")).toBe(true);
    expect(isSpikeRoute("/spike/pr/[tab]/(review)/diff")).toBe(true);
    expect(isSpikeRoute("/")).toBe(false);
    expect(isSpikeRoute(null)).toBe(false);
  });

  it("reads a tab key only from digits", () => {
    expect(parseTab("4")).toBe(4);
    expect(parseTab("ledger")).toBeNull();
    expect(parseTab("4.5")).toBeNull();
    expect(parseTab(undefined)).toBeNull();
  });
});

describe("the tab the URL names", () => {
  const tabs = (activeKey: number | null, loaded = true) => ({ loaded, keys: [1, 2], activeKey });

  it("waits for the tab list, then says a closed tab is not open", () => {
    expect(prTabState(1, tabs(1, false), null)).toEqual({ kind: "loading" });
    expect(prTabState(9, tabs(1), null)).toEqual({ kind: "missing" });
    expect(prTabState(null, tabs(1), null)).toEqual({ kind: "missing" });
  });

  it("selects a tab the URL names that the service has behind another", () => {
    expect(prTabState(2, tabs(1), null)).toEqual({ kind: "selecting", idx: 1 });
    expect(prTabState(2, tabs(2), null)).toEqual({ kind: "open", tab: 2 });
  });

  it("follows the service once the two agreed and the service moved on", () => {
    expect(prTabState(2, tabs(1), 2)).toEqual({ kind: "followed", active: 1 });
  });
});

describe("the view each page draws", () => {
  it("draws the Tour over a branch or PR diff without asking the engine for a mode", () => {
    const branch = ledger("branch");
    expect(pageViewFor(branch, "tour").mode).toBe("tour");
    expect(pageViewFor(branch, "diff")).toBe(branch);
    expect(tourDrawable(ledger("pr"))).toBe(true);
    expect(tourDrawable(ledger("unstaged"))).toBe(false);
  });

  it("draws the Diff of the source a Tour left by the old shell came from", () => {
    expect(diffSourceOf(ledger("tour", "pr"))).toBe("pr");
    expect(diffSourceOf(ledger("tour", "branch"))).toBe("branch");
    expect(pageViewFor(ledger("tour", "pr"), "diff").mode).toBe("pr");
  });
});

describe("the pages a tab keeps", () => {
  it("keeps the pages visited on this tab and none from another", () => {
    const visited = new Set([visitKey(1, "diff"), visitKey(2, "tour")]);
    expect(keptPages(1, visited)).toEqual(["diff"]);
    visited.add(visitKey(1, "tour"));
    expect(keptPages(1, visited)).toEqual(["tour", "diff"]);
    expect(keptPages(3, visited)).toEqual([]);
  });
});
