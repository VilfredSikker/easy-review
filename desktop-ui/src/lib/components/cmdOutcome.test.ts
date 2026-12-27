import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));

describe("actions that report success", () => {
  it.each([
    ["TriageCard.svelte", "delete_review_artifact"],
    ["rpanel/FindingsTab.svelte", "delete_review_artifact"],
    ["rpanel/FindingsTab.svelte", "run_ai_validate"],
    ["shell/TopBar.svelte", "change_base"],
    ["PrUrlModal.svelte", "open_pr_url"],
  ])("%s waits for %s to succeed", (file, command) => {
    const calls = readFileSync(join(here, file), "utf8")
      .split("\n")
      .filter((line) => line.includes(`app.cmd("${command}"`));
    expect(calls.length).toBeGreaterThan(0);
    for (const call of calls) expect(call).toContain("{ throwOnError: true }");
  });

  it("PreviewComposer keeps the typed text until the save succeeds", () => {
    const src = readFileSync(join(here, "PreviewComposer.svelte"), "utf8");
    expect(src).not.toContain("void app.cmd(");
    expect(src).toContain("await app.cmd(command, args, { throwOnError: true });");
  });
});
