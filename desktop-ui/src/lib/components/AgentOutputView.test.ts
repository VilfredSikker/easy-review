import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const agentOutput = readFileSync(join(here, "AgentOutputView.svelte"), "utf8");
const exportReview = readFileSync(join(here, "ExportReviewView.svelte"), "utf8");

describe("Copy findings JSON", () => {
  it("offers no revision picker, since the copy always reads the active review", () => {
    expect(agentOutput).not.toContain("<select");
    expect(agentOutput).not.toContain("selectedRevisionId");
    expect(agentOutput).not.toContain("selected revision");
  });

  it("says why a copy failed", () => {
    for (const src of [agentOutput, exportReview]) {
      expect(src).toContain('app.showToast("error", `Copy failed: ');
      expect(src).toContain("asErError(e).message");
    }
  });
});
