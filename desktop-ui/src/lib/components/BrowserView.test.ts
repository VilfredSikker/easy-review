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
    for (const id of ["browser-back", "browser-forward"]) {
      expect(button(id)).toContain("disabled={!hasPage}");
    }
    expect(button("browser-copy-annotations")).toContain("disabled={copyablePageCount === 0}");
  });

  it("shows annotate as pressed and keeps its count badge", () => {
    expect(button("browser-annotate")).toContain("aria-pressed={browser.annotateMode}");
    expect(button("browser-annotate")).toContain('data-testid="browser-annotation-count"');
  });

  it("copies this page from the icon, and keeps its disabled state", () => {
    expect(button("browser-copy-annotations")).toContain('copyAnnotationsFor("page")');
    expect(button("browser-copy-annotations")).toContain("disabled={copyablePageCount === 0}");
    expect(src).toContain("render: exportReview");
  });

  it("hands the native menu its enabled states, and routes each action back", () => {
    expect(button("browser-more")).toContain("onclick={openMenu}");
    const open = src.slice(src.indexOf("function openMenu"), src.indexOf("function onMenuAction"));
    for (const field of [
      "tipsOn: browser.showAnnotationTooltips",
      "canClearPage: pageHasAnnotations",
      "canClearAll: (pageView.current?.ui_annotations?.length ?? 0) > 0",
      "canCopyPage: copyablePageCount > 0",
      "canCopyAll: copyableTotal > 0",
      "canCopyLink: hasPage",
      "confirmClearPage: clearPageArmed",
      "confirmClearAll: clearAllArmed",
    ]) {
      expect(open).toContain(field);
    }
    const route = src.slice(src.indexOf("function onMenuAction"), src.indexOf("function copyAnnotationsFor"));
    expect(route).toContain('case "clear_page":\n        void clearAnnotationsPage();');
    expect(route).toContain('case "clear_all":\n        void clearAnnotationsAll();');
    expect(route).toContain('copyAnnotationsFor("page")');
    expect(route).toContain('copyAnnotationsFor("all")');
    expect(route).toContain("copyLink()");
    expect(src).not.toContain("AnchoredMenu");
    expect(src).not.toContain("menuOpen");
  });

  it("drops a pending clear confirm when the tab or page changes, and on destroy", () => {
    expect(src).toContain("const pendingClearScope = $derived(");
    expect(src).toMatch(/pendingClearScope = \$derived\(`\$\{activeTab\}\|\$\{currentPageUrl\(\)\}`\);/);
    const at = src.indexOf("void pendingClearScope;");
    expect(at).toBeGreaterThan(0);
    expect(src.slice(at, at + 80)).toContain("untrack(resetPendingClear);");
    const destroy = src.slice(src.indexOf("onDestroy(() => {"));
    expect(destroy.slice(0, 200)).toContain("resetPendingClear();");
  });

  it("turns annotation off, and only off, when the page asks", () => {
    expect(src).toContain("if (data.__er_annotate_off !== true) return false;");
    expect(src).toContain("void browser.setAnnotateMode(false);");
    expect(src).not.toMatch(/__er_annotate_off[^\n]*setAnnotateMode\(true/);
  });

  it("opens externally only for an http(s) page, and reloads from the typed address too", () => {
    expect(button("browser-open-external")).toContain("disabled={!canOpenExternally}");
    expect(button("browser-open-external")).toContain("onclick={openCurrentExternally}");
    expect(src).toContain("hasPage && isExternalHttpUrl(currentPageUrl())");
    const body = src.slice(src.indexOf("function openCurrentExternally"), src.indexOf("async function copyLink"));
    expect(body).toContain("if (!isExternalHttpUrl(url)) return;");
    expect(button("browser-reload")).toContain("disabled={!canReload}");
    expect(src).toContain("browser.url.trim() || urlInput.trim()");
  });

  it("leaves the native page in place while the menu is open", () => {
    expect(src).toContain("const nativeWebviewVisible = $derived(showBrowserPane);");
    expect(button("browser-more")).not.toContain("aria-pressed");
  });

  it("presents the pane once per frame and never hides or rebuilds it for a modal", () => {
    expect(src).toContain("requestAnimationFrame(presentPane)");
    expect(src).toContain("if (movingFrames > MOVING_FRAME_CAP) moving = [];");
    expect(src).toContain("browserPresent(tab, bounds)");
    expect(src).not.toContain("browserHide");
    expect(src).not.toContain("stores/overlay.svelte");
    const destroy = src.slice(src.indexOf("onDestroy(() => {"), src.indexOf("onDestroy(() => {") + 800);
    expect(destroy).not.toContain("browserPresent");
  });

  it("keeps the placeholder visible while the address is empty", () => {
    expect(src).toContain("urlBarFocused || !urlInput.trim()");
  });
});
