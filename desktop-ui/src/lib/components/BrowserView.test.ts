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

  it("sends back, forward, stop and reload to the active tab's browser as commands", () => {
    expect(button("browser-back")).toContain('stepPage("back")');
    expect(button("browser-forward")).toContain('stepPage("forward")');
    expect(button("browser-stop")).toContain('stepPage("stop")');
    expect(src).toContain('void stepPage("reload");');
    const body = src.slice(src.indexOf("async function stepPage"), src.indexOf("function applyPageLocation"));
    expect(body).toContain("const tab = activeTab;");
    expect(body).toContain("await browser.step(step, tab);");
    expect(src).not.toMatch(/browserBack|browserForward|browserReload|browserNavigate/);
  });

  it("leaves the address bar to the navigation state", () => {
    const body = src.slice(src.indexOf("async function stepPage"), src.indexOf("function applyPageLocation"));
    expect(body).not.toContain("urlInput");
    expect(body).not.toContain("paneLoading");
    expect(src).toContain("const snapUrl = browser.address;");
    expect(src).toContain("if (!urlBarFocused) urlInput = href;");
  });

  it("disables back and forward when the page has no history that way", () => {
    expect(button("browser-back")).toContain("disabled={!canGoBack}");
    expect(button("browser-forward")).toContain("disabled={!canGoForward}");
    expect(src).toContain("const canGoBack = $derived(hasPage && nav.can_go_back);");
    expect(src).toContain("const canGoForward = $derived(hasPage && nav.can_go_forward);");
  });

  it("shows stop while the page loads and reload otherwise", () => {
    const at = src.indexOf("{#if pageLoading}");
    const stop = src.indexOf('data-testid="browser-stop"');
    const otherwise = src.indexOf("{:else}", at);
    const reload = src.indexOf('data-testid="browser-reload"');
    expect(at).toBeGreaterThan(0);
    expect(at < stop && stop < otherwise && otherwise < reload).toBe(true);
    expect(src).toContain("const pageLoading = $derived(hasPage && nav.loading);");
  });

  it("shows a failed load and a popup it opened outside in the strip, above the native page", () => {
    const strip = src.slice(src.indexOf("{#if paneFailure}"), src.indexOf("{#if pinDeleteTarget}"));
    const pane = src.slice(src.indexOf("bind:this={browserPaneEl}"));
    expect(src).toContain("nav.failure ? { url: nav.failure.url, message: nav.failure.message } : null");
    expect(strip).toContain('data-testid="browser-failure-retry"');
    expect(strip).toContain("onclick={() => void retryFailure()}");
    expect(strip).toContain('data-testid="browser-failure-open"');
    expect(strip).toContain("onclick={openShownFailureExternally}");
    expect(strip).toContain('data-testid="browser-opened-externally"');
    expect(strip).toContain("Opened in your browser");
    expect(src.indexOf("{#if paneFailure}")).toBeLessThan(src.indexOf("bind:this={browserPaneEl}"));
    expect(pane).not.toContain("paneFailure");
    expect(pane).not.toContain("opened_externally");
    expect(src).toContain("if (failed) await navigateBrowser(failed.url, activeTab);");
  });

  it("clears the popup notice after a few seconds or on the next navigation", () => {
    expect(src).toContain("const popupKey = $derived(popupNoticeKey(activeTab, hasPage, nav));");
    expect(src).toContain("popupKey !== null && popupKey !== dismissedPopup ? nav.opened_externally : null");
    expect(src).toMatch(/setTimeout\(\(\) => \{\s*dismissedPopup = key;\s*\}, POPUP_NOTICE_MS\);/);
    expect(src).toContain("return () => clearTimeout(timer);");
  });

  it("has no proxy fallback or iframe page", () => {
    expect(src).not.toContain("useProxyFallback");
    expect(src).not.toMatch(/<iframe/);
  });

  it("dims history, reload, open and copy when there is nothing to act on", () => {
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
