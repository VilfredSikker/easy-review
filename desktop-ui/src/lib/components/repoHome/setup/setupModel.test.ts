import { describe, expect, it } from "bun:test";
import { duration, instructionRows, profileRows, runLine, stepLabel, stepSource, thresholdFrom, wroteLine } from "./setupModel";
import { githubReads } from "$lib/repoSetup";
import { plan, summary } from "$lib/repoSetupFixture";
import { lastRun } from "./setupFixture";

describe("setup model", () => {
  it("reads a run's duration, source and writes", () => {
    expect([duration(400), duration(8200), duration(110_000)]).toEqual(["<1 s", "8 s", "1 m 50 s"]);
    expect(stepSource({ agent: null })).toBe("No agent");
    expect(stepSource({ agent: "claude" })).toBe("Agent claude, read-only");
    expect(wroteLine({ wrote: ["memory", "profile"] })).toBe("memory, repo profile");
    expect(wroteLine({ wrote: [] })).toBe("Nothing");
    expect(runLine(lastRun(), () => "25 Dec, 17:30")).toBe("25 Dec, 17:30 · 1 m 59 s");
  });

  it("lists instruction files as same or changed, with the ADRs as one row", () => {
    const files = [
      { path: "CLAUDE.md", status: "current" as const },
      { path: "REVIEW.md", status: "changed" as const },
      { path: "docs/adr/0001-posting.md", status: "current" as const },
      { path: "docs/adr/0002-balances.md", status: "added" as const },
    ];
    expect(instructionRows(files, true).map(({ path, label }) => [path, label])).toEqual([
      ["CLAUDE.md", "Same"],
      ["REVIEW.md", "Changed since setup"],
      ["docs/adr/ (2)", "1 new"],
    ]);
    expect(instructionRows(files, false).map((row) => row.label)).toEqual(["Not read yet", "Not read yet", "Not read yet"]);
  });

  it("names the GitHub feedback step and the reads the plan expects", () => {
    expect(stepLabel("read_github_feedback")).toBe("GitHub feedback");
    expect(stepLabel("condense_github_replies")).toBe("Condense GitHub replies");
    expect(githubReads(plan({ githubCalls: 111 }))).toBe("GitHub reads: about 111");
    expect(githubReads(plan())).toBeNull();
  });

  it("leaves empty profile rows out and reads a threshold", () => {
    expect(profileRows(summary).map((row) => row.label)).toEqual(["Languages", "Build", "Test"]);
    expect([thresholdFrom("30%"), thresholdFrom(" 45 "), thresholdFrom("0"), thresholdFrom("101"), thresholdFrom("x")]).toEqual(
      [30, 45, null, null, null],
    );
  });
});
