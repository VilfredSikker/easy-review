import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const src = readFileSync(
  join(dirname(fileURLToPath(import.meta.url)), "BrowserView.svelte"),
  "utf8",
);

function button(testid: string): string {
  const at = src.indexOf(`data-testid="${testid}"`);
  expect(at).toBeGreaterThan(0);
  return src.slice(src.lastIndexOf("<button", at), src.indexOf("</button>", at));
}

describe("BrowserView toolbar", () => {
  it("names every icon button for the tooltip and the screen reader", () => {
    const names: Record<string, string> = {
      "browser-back": "Back",
      "browser-forward": "Forward",
      "browser-reload": "Reload page",
      "browser-open-external": "Open in browser",
      "browser-annotate": "Annotate",
      "browser-copy-annotations": "Copy annotations",
      "browser-more": "More actions",
      "browser-close": "Close browser view",
    };
    for (const [id, name] of Object.entries(names)) {
      expect(button(id)).toContain(`aria-label="${name}"`);
      expect(button(id)).toContain("title=");
    }
  });

  it("has no text Go or Refresh button, and Enter still goes", () => {
    expect(src).not.toMatch(/>\s*Go\s*</);
    expect(src).not.toMatch(/>\s*Refresh\s*</);
    expect(src).toContain('if (e.key === "Enter")');
    expect(src).toContain("void go();");
  });

  it("sends back and forward to the active tab's browser", () => {
    expect(button("browser-back")).toContain("stepHistory(browserBack)");
    expect(button("browser-forward")).toContain("stepHistory(browserForward)");
    expect(src).toContain("const tab = activeTab;");
    expect(src).toContain("await step(tab);");
  });

  it("leaves the address bar to the page's own location report", () => {
    const body = src.slice(src.indexOf("async function stepHistory"), src.indexOf("function applyPageLocation"));
    expect(body).not.toContain("urlInput");
    expect(body).not.toContain("paneLoading");
  });

  it("dims history, reload, open and copy when there is nothing to act on", () => {
    for (const id of ["browser-back", "browser-forward", "browser-reload", "browser-open-external"]) {
      expect(button(id)).toContain("disabled={!hasPage}");
    }
    expect(button("browser-copy-annotations")).toContain("disabled={!pageHasAnnotations}");
  });

  it("shows annotate as pressed and keeps its count badge", () => {
    expect(button("browser-annotate")).toContain("aria-pressed={browser.annotateMode}");
    expect(button("browser-annotate")).toContain('data-testid="browser-annotation-count"');
  });

  it("copies this page from the icon and the menu, and all from the menu", () => {
    expect(button("browser-copy-annotations")).toContain('copyAnnotationsFor("page")');
    expect(button("browser-menu-copy-page-annotations")).toContain('copyAnnotationsFor("page")');
    expect(button("browser-menu-copy-all-annotations")).toContain('copyAnnotationsFor("all")');
    expect(button("browser-menu-copy-page-annotations")).toContain("disabled={!pageHasAnnotations}");
    expect(button("browser-menu-copy-all-annotations")).toContain("disabled={totalAnnotations === 0}");
    expect(src).toContain("render: exportReview");
  });

  it("carries the disabled states into the menu", () => {
    expect(button("browser-menu-clear-page")).toContain("disabled={!pageHasAnnotations}");
    expect(button("browser-menu-clear-all")).toContain("disabled={(pageView.current?.ui_annotations?.length ?? 0) === 0}");
    expect(button("browser-menu-copy-link")).toContain("disabled={!hasPage}");
  });
});
