import { describe, expect, it } from "bun:test";
import { plan, setup, summary } from "./repoSetupFixture";
import { focusTarget, canStart, changedFiles, progressLines, repoSetupKey, setupPane, setupRowDescription } from "./repoSetup";

describe("repo setup", () => {
  it("keys the resource by the repo root", () => {
    expect(repoSetupKey("/r")).toEqual({ kind: "repo_setup", root: "/r" });
  });

  it("names the cost and what will be read before anything runs", () => {
    expect(setupRowDescription(setup())).toBe(
      "Not set up · 2 agent calls to read 2 instruction files at main@0123456789ab",
    );
    expect(setupRowDescription(setup({ plan: plan({ agentCalls: 1, instructionFiles: [] }) }))).toBe(
      "Not set up · 1 agent call to read 0 instruction files at main@0123456789ab",
    );
  });

  it("says how many instruction files changed for a re-run", () => {
    const stale = setup({ status: "stale", plan: plan({ changed: ["CLAUDE.md"], added: ["AGENTS.md"] }) });
    expect(setupRowDescription(stale)).toBe("2 instruction files changed on main · 2 agent calls");
    expect(changedFiles(stale.plan!).map((file) => `${file.mark}${file.path}`)).toEqual(["+AGENTS.md", "~CLAUDE.md"]);
  });

  it("tells a current, an unavailable and a failed setup apart", () => {
    expect(setupRowDescription(setup({ status: "current", offer: false, plan: plan({ unchanged: true, agentCalls: 0 }) }))).toBe(
      "Set up from main@0123456789ab",
    );
    expect(setupRowDescription(setup({ status: "unavailable", plan: null, reason: "no GitHub remote", detail: "no GitHub remote: gh said 404" }))).toBe(
      "Not available: no GitHub remote",
    );
    expect(setupRowDescription(setup({ status: "failed", reason: "digest refused" }))).toBe("Failed: digest refused");
    expect(setupRowDescription(null)).toBe("Open a local repository to set it up");
  });

  it("starts only from a plan and never twice", () => {
    expect(canStart(setup())).toBe(true);
    expect(canStart(setup({ status: "running" }))).toBe(false);
    expect(canStart(setup({ status: "checking", plan: null }))).toBe(false);
    expect(canStart(setup({ status: "unavailable", plan: null }))).toBe(false);
  });

  it("picks the pane: offer, progress, then the summary once it is read", () => {
    expect(setupPane(setup())).toBe("offer");
    expect(setupPane(setup({ status: "running" }))).toBe("progress");
    expect(setupPane(setup({ status: "done" }))).toBe("waiting");
    expect(setupPane(setup({ status: "done", summary }))).toBe("summary");
    expect(setupPane(setup({ status: "current", summary }))).toBe("summary");
    expect(setupPane(setup({ status: "failed", reason: "x" }))).toBe("failed");
  });

  it("never focuses the start button, so Enter or Space on an offer that opened by itself starts nothing", () => {
    expect(focusTarget("offer")).toBe("later");
    expect(focusTarget("failed")).toBe("later");
    expect(focusTarget("waiting")).toBe("later");
    expect(focusTarget("summary")).toBe("accept");
    expect(focusTarget("progress")).toBe("hide");
  });

  it("shows the setup task's status lines, last ones kept", () => {
    const log = [
      { source: "stdout", text: "raw" },
      ...Array.from({ length: 10 }, (_, i) => ({ source: "status", text: `setup: ${i}` })),
    ];
    expect(progressLines(log)).toEqual(Array.from({ length: 8 }, (_, i) => `setup: ${i + 2}`));
  });
});

