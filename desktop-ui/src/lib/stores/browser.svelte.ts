// Browser pane state — the active tab's browser, from the tab's `view`
// resource (`browserView`).
// Annotations live in the page view's `ui_annotations` (from `ui_annotations(tab)`).

import { app } from "./app.svelte";
import { browserView } from "./tabsResource.svelte";
import { DEFAULT_DEV_URL, defaultDevUrl, pageKey, urlPath } from "./browserUrl";
import type { UiDomContext } from "$lib/pageTypes";
export { DEFAULT_DEV_URL, defaultDevUrl, pageKey, urlPath };

export type BrowserLayout = "hidden" | "split" | "fullscreen";

class BrowserStore {
  get open(): boolean {
    return this.layout !== "hidden";
  }

  get url(): string {
    return browserView.read().url;
  }

  get layout(): BrowserLayout {
    const l = browserView.read().layout;
    if (l === "split" || l === "fullscreen") return l;
    return "hidden";
  }

  get splitRatio(): number {
    return browserView.read().split_ratio;
  }

  get annotateMode(): boolean {
    return browserView.read().annotate_mode;
  }

  get showAnnotationTooltips(): boolean {
    return browserView.read().show_tooltips;
  }

  scrollToId = $state<string | null>(null);

  highlightPinId = $state<string | null>(null);

  /** Click intercepted by the page content-script, awaiting composer. */
  pendingIframeClick = $state<{
    x: number;
    y: number;
    w: number;
    h: number;
    selector: string | null;
    element_context?: string | null;
    dom_context?: UiDomContext | null;
  } | null>(null);

  private async update(args: Record<string, unknown>) {
    await app.cmd("update_tab_browser", { tab: browserView.tab, ...args });
  }

  async setLayout(layout: BrowserLayout) {
    await this.update({ layout });
  }

  async cycleLayout() {
    await app.cmd("cycle_tab_browser_layout", { tab: browserView.tab });
  }

  toggleOpen() {
    void (this.layout === "hidden" ? this.setLayout("split") : this.setLayout("hidden"));
  }

  /** Persist tab URL. Pass `navigate: true` to also load it in the review webview. */
  async setUrl(next: string, opts?: { navigate?: boolean }) {
    await this.update({
      url: next,
      navigate: opts?.navigate ?? false,
    });
  }

  async setAnnotateMode(v: boolean) {
    await this.update({ annotate: v });
  }

  async setShowAnnotationTooltips(v: boolean) {
    await this.update({ tooltips: v });
  }

  async setSplitRatio(r: number) {
    await this.update({ splitRatio: r });
  }
}

export const browser = new BrowserStore();
