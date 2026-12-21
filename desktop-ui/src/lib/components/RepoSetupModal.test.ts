import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const modal = readFileSync(join(here, "RepoSetupModal.svelte"), "utf8");
const view = readFileSync(join(here, "RepoSetupView.svelte"), "utf8");
const palette = readFileSync(join(here, "CommandPalette.svelte"), "utf8");

describe("RepoSetupModal", () => {
  it("opens on its own only for an offer, and closing an offer dismisses it", () => {
    expect(modal).toContain("repoSetupPanel.open || (setup?.offer ?? false)");
    expect(modal).toContain("if (setup?.offer) void repoSetupResource.dismiss();");
  });

  it("follows a running setup through the task log plumbing", () => {
    expect(modal).toContain("tasksAdapter.follow(id, true,");
    expect(modal).toContain("progressLines(log)");
  });

  it("edits risk rules in the existing Settings editor", () => {
    expect(modal).toContain('app.openSettings("risk-rules")');
  });

  it("shows the cost on the start button and the memory as read-only", () => {
    expect(view).toContain("{agentCalls(plan)}");
    expect(view).toContain("read-only here");
    expect(view).toContain("<RiskTierPill tier={rule.tier} />");
  });

  it("is a row of the command palette's AI hub", () => {
    expect(palette).toContain('id: "ai-repo-setup"');
    expect(palette).toContain("setupRowDescription(repoSetupResource.setup)");
  });
});
