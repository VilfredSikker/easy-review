import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { TOOLTIP_DELAY_MS } from "$lib/tooltipPosition";

const here = dirname(fileURLToPath(import.meta.url));
const tooltip = readFileSync(join(here, "Tooltip.svelte"), "utf8");
const quick = readFileSync(join(here, "..", "overview", "QuickActions.svelte"), "utf8");

describe("Tooltip", () => {
  it("is announced as the trigger's description and opens after the short delay", () => {
    expect(TOOLTIP_DELAY_MS).toBe(150);
    expect(tooltip).toContain('role="tooltip"');
    expect(tooltip).toContain("{@render children(id)}");
    expect(tooltip).toContain("setTimeout(() => void show(), TOOLTIP_DELAY_MS)");
    expect(tooltip).toContain("var(--color-card)");
  });

  it("takes no layout while closed and does not count toward a scroll container", () => {
    expect(tooltip).toMatch(/\.tip \{[^}]*display: none;[^}]*position: fixed;/);
    expect(tooltip).toMatch(/\.tip\.open \{\s*display: block;/);
    expect(tooltip).toContain("tooltipPosition(");
  });

  it("opens on keyboard focus and hover, and hides on leave, press, blur, scroll and Escape", () => {
    expect(tooltip).toContain("onpointerenter={schedule}");
    expect(tooltip).toContain('e.target.matches(":focus-visible")');
    expect(tooltip).toContain("onpointerleave={hide}");
    expect(tooltip).toContain("onpointerdown={hide}");
    expect(tooltip).toContain("onfocusout={hide}");
    expect(tooltip).toContain('if (e.key === "Escape") hide();');
    expect(tooltip).toContain('window.addEventListener("scroll", hide, true);');
  });
});

describe("Tooltip window listeners", () => {
  it("attaches keydown, scroll and resize only while open", () => {
    const effect = tooltip.match(/\$effect\(\(\) => \{\s*if \(!open\) return;[\s\S]*?\n {2}\}\);/)?.[0] ?? "";
    expect(effect).toContain('window.addEventListener("keydown"');
    expect(effect).toContain('window.addEventListener("scroll"');
    expect(effect).toContain('window.addEventListener("resize"');
    expect(effect).toContain('window.removeEventListener("keydown"');
    expect(effect).toContain('window.removeEventListener("scroll"');
    expect(effect).toContain('window.removeEventListener("resize"');
    const outside = tooltip.replace(effect, "");
    expect(outside).not.toContain("window.addEventListener");
  });

  it("lets the host receive pointer events over a disabled control", () => {
    expect(tooltip).toMatch(/\.tip-host :global\(:disabled\) \{\s*pointer-events: none;/);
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
