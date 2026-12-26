import { describe, expect, it } from "bun:test";
import { diffSourceOf, sourceOfView, tourDrawable } from "./diffSource";

const tour = (scope: string) => ({ available: true, fresh: true, scope, title: "", overviewMarkdown: "", pillars: [] });

describe("diffSourceOf", () => {
  it("reads a tab still in the engine's Tour as the diff its tour covers", () => {
    expect(diffSourceOf("tour", "pr")).toBe("pr");
    expect(diffSourceOf("tour", "branch")).toBe("branch");
    expect(diffSourceOf("tour", undefined)).toBe("branch");
    expect(diffSourceOf("staged", "pr")).toBe("staged");
    expect(diffSourceOf(undefined, undefined)).toBe("branch");
  });
});

describe("tourDrawable", () => {
  it("draws the Tour over the branch and PR diffs only", () => {
    expect(tourDrawable({ mode: "branch", tour: tour("branch") })).toBe(true);
    expect(tourDrawable({ mode: "pr", tour: tour("pr") })).toBe(true);
    expect(tourDrawable({ mode: "tour", tour: tour("pr") })).toBe(true);
    expect(tourDrawable({ mode: "unstaged", tour: tour("branch") })).toBe(false);
    expect(tourDrawable({ mode: "history", tour: tour("branch") })).toBe(false);
    expect(sourceOfView(null)).toBe("branch");
  });
});
