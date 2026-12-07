import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const tooltip = readFileSync(join(here, "Tooltip.svelte"), "utf8");
const quick = readFileSync(join(here, "..", "overview", "QuickActions.svelte"), "utf8");

describe("Tooltip", () => {
  it("shows after 150 ms on hover and is announced as the trigger's description", () => {
    expect(tooltip).toContain('role="tooltip"');
    expect(tooltip).toContain("{@render children(id)}");
    expect(tooltip).toMatch(/\.tip-host:hover > \.tip \{[^}]*opacity 80ms ease 150ms/);
    expect(tooltip).toContain("var(--color-card)");
  });
});

describe("QuickActions", () => {
  it("uses the app tooltip rather than the native title delay", () => {
    expect(quick).not.toMatch(/\btitle=/);
    const buttons = quick.match(/<button\b/g)?.length ?? 0;
    expect(buttons).toBeGreaterThan(0);
    expect(quick.match(/<Tooltip text=/g)?.length).toBe(buttons);
    expect(quick.match(/aria-describedby=\{tipId\}/g)?.length).toBe(buttons);
  });
});
