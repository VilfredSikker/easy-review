import { describe, expect, it } from "bun:test";
import { tourPageState, tourSourceMode } from "./tourPage";

const tour = (available: boolean, scope = "branch") => ({
  available,
  fresh: true,
  scope,
  title: "Ledger rework",
  overviewMarkdown: "",
  pillars: [],
});

describe("tourPageState", () => {
  it("is off whenever the Tour view is switched off", () => {
    expect(tourPageState({ mode: "branch", tour: tour(true) }, { viewTour: false })).toBe("off");
    expect(tourPageState(null, { viewTour: false })).toBe("off");
  });

  it("asks for the branch diff from a working-tree or History source", () => {
    expect(tourPageState({ mode: "unstaged", tour: tour(true) }, { viewTour: true })).toBe("source");
    expect(tourPageState({ mode: "staged", tour: tour(true) }, { viewTour: true })).toBe("source");
    expect(tourPageState({ mode: "history", tour: tour(true) }, { viewTour: true })).toBe("source");
  });

  it("draws a tour on the branch and PR diffs, and says so when there is none", () => {
    expect(tourPageState({ mode: "branch", tour: tour(true) }, { viewTour: true })).toBe("ready");
    expect(tourPageState({ mode: "pr", tour: tour(true, "pr") }, undefined)).toBe("ready");
    expect(tourPageState({ mode: "tour", tour: tour(true, "pr") }, undefined)).toBe("ready");
    expect(tourPageState({ mode: "branch", tour: tour(false) }, undefined)).toBe("empty");
    expect(tourPageState(null, undefined)).toBe("loading");
  });
});

describe("tourSourceMode", () => {
  it("returns a PR tour to the PR diff with its number, and any other to the branch", () => {
    expect(tourSourceMode({ tour: tour(true, "pr") }, 42)).toEqual({ mode: "pr_diff", prNumber: 42 });
    expect(tourSourceMode({ tour: tour(true) }, 42)).toEqual({ mode: "branch" });
    expect(tourSourceMode(null, null)).toEqual({ mode: "branch" });
  });
});
