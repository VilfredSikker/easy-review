import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const modal = readFileSync(join(here, "RepoSetupModal.svelte"), "utf8");
const view = readFileSync(join(here, "RepoSetupView.svelte"), "utf8");
const palette = readFileSync(join(here, "CommandPalette.svelte"), "utf8");

describe("RepoSetupModal", () => {
  it("opens on its own only for an offer, and Not now closes it at once and dismisses it", () => {
    expect(modal).toContain("repoSetupPanel.open || offered");
    expect(modal).toContain("hidden = setup.root;");
    expect(modal).toContain("void repoSetupResource.dismiss();");
  });

  it("focuses Not now, never Run setup, so Enter or Space after an auto-open queues no task", () => {
    expect(modal).toContain('focusSelector="[data-rs-focus]"');
    expect(view).not.toContain("data-rs-primary");
    const run = view.slice(view.indexOf("data-rs-start"), view.indexOf("Run setup"));
    expect(run).not.toContain("data-rs-focus");
    expect(view).toContain('data-rs-focus={focus === "later" || undefined}');
  });

  it("rechecks the repo when the panel is opened from the palette", () => {
    const store = readFileSync(join(here, "../stores/repoSetupResource.svelte.ts"), "utf8");
    expect(store).toContain("void repoSetupResource.recheck();");
  });

  it("follows a running setup through the task log plumbing", () => {
    expect(modal).toContain("tasksAdapter.follow(id, true,");
    expect(modal).toContain("progressLines(log)");
  });

  it("edits risk rules in the existing Settings editor", () => {
    expect(modal).toContain('openSettings(nav, "risk-rules")');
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
