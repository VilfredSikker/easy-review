import { describe, expect, it } from "bun:test";
import type { PageView, TourView } from "$lib/pageTypes";
import { PageVisits, diffSourceOf, pageViewFor, parseTab, prPageOf, tourDrawable } from "./prTab";

const ledger = (mode: PageView["mode"], scope: TourView["scope"] = "branch") =>
  ({ mode, branch: "ledger", tour: { scope } }) as unknown as PageView;

describe("the PR page routes", () => {
  it("names the page of each PR route and nothing else", () => {
    expect(prPageOf("/pr/[tab]/tour")).toBe("tour");
    expect(prPageOf("/pr/[tab]/diff")).toBe("diff");
    expect(prPageOf("/")).toBeNull();
    expect(prPageOf(null)).toBeNull();
  });

  it("reads a tab key only from digits", () => {
    expect(parseTab("4")).toBe(4);
    expect(parseTab("ledger")).toBeNull();
    expect(parseTab("4.5")).toBeNull();
    expect(parseTab(undefined)).toBeNull();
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
  it("keeps each page once seen, in the order seen, and forgets them on another tab", () => {
    const visits = new PageVisits();
    expect(visits.see(1, "tour")).toEqual(["tour"]);
    const both = visits.see(1, "diff");
    expect(both).toEqual(["tour", "diff"]);
    expect(visits.see(1, "tour")).toBe(both);
    expect(visits.see(1, null)).toBe(both);
    expect(visits.see(2, "diff")).toEqual(["diff"]);
  });
});
