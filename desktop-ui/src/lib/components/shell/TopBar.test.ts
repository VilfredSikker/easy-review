import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const src = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "TopBar.svelte"), "utf8");

describe("TopBar", () => {
  it("collapses by its own width, not the window's, so open side panels cannot crowd it", () => {
    expect(src).toMatch(/<header\s+class="@container /);
    expect(src).not.toMatch(/[\s"]max-\[\d+px\]:hidden/);
  });

  it("clips the breadcrumb so its stats never paint over the live and running pills", () => {
    expect(src).toMatch(/<nav class="[^"]*\boverflow-hidden\b/);
  });

  it("drops the code stat before the whole stat group", () => {
    expect(src).toContain('data-testid="context-code-stat"');
    expect(src).toMatch(/@max-\[960px\]:hidden[^"]*\{codeFilterActive/);
    expect(src).toMatch(/@max-\[760px\]:hidden" data-testid="crumb-stat"/);
  });
});
