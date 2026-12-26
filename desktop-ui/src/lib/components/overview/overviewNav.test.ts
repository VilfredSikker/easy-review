import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { overviewSectionOf, overviewSectionStep } from "./overviewSection";

describe("overviewSectionStep", () => {
  it("pushes the tab's Overview from another review page, and replaces the Overview's own entry", () => {
    expect(overviewSectionStep({ to: "diff", tab: 4 }, "triage", null)).toEqual({
      go: { to: "overview", tab: 4, section: "triage" },
      replace: false,
    });
    expect(overviewSectionStep({ to: "overview", tab: 4 }, "branch", null)).toEqual({
      go: { to: "overview", tab: 4, section: "branch" },
      replace: true,
    });
  });

  it("pushes from a tab page outside the review and from Settings, for the active tab", () => {
    expect(overviewSectionStep({ to: "log", tab: 2 }, "diagrams", 9)).toEqual({
      go: { to: "overview", tab: 2, section: "diagrams" },
      replace: false,
    });
    expect(overviewSectionStep({ to: "settings" }, "diagrams", 3)).toEqual({
      go: { to: "overview", tab: 3, section: "diagrams" },
      replace: false,
    });
  });

  it("scrolls in place to the section already in the URL", () => {
    expect(overviewSectionStep({ to: "overview", tab: 1, section: "triage" }, "triage", 1)).toBe("shown");
  });

  it("does nothing with no tab to show", () => {
    expect(overviewSectionStep({ to: "inbox" }, "triage", null)).toBeNull();
    expect(overviewSectionStep(null, "triage", null)).toBeNull();
  });
});

describe("overviewSectionOf", () => {
  it("reads a known section and drops anything else", () => {
    expect(overviewSectionOf("branch")).toBe("branch");
    expect(overviewSectionOf("northwind")).toBeNull();
    expect(overviewSectionOf(undefined)).toBeNull();
  });
});

describe("showOverviewSection", () => {
  it("opens the rail and the fold before it navigates", () => {
    const src = readFileSync(join(import.meta.dir, "overviewNav.ts"), "utf8");
    const fn = src.slice(src.indexOf("export async function showOverviewSection"), src.indexOf("export async function scrollToOverviewSection"));
    const go = fn.indexOf("nav.go(");
    expect(fn.indexOf("rightRail.expand();")).toBeGreaterThan(-1);
    expect(fn.indexOf("rightRail.expand();")).toBeLessThan(go);
    expect(fn.indexOf("overviewCollapse.open(fold);")).toBeLessThan(go);
  });
});
