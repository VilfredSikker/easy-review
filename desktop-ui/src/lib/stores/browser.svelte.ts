// Browser pane state — the active tab's browser, from the tab's `view`
// resource (`browserView`).
// Annotations live in the page view's `ui_annotations` (from `ui_annotations(tab)`).

import { app } from "./app.svelte";
import { browserView } from "./tabsResource.svelte";
import { navAddress } from "./browserView";
import { browserPresent } from "./browserHost";
import { DEFAULT_DEV_URL, defaultDevUrl, pageKey, urlPath } from "./browserUrl";
import type { UiDomContext } from "$lib/pageTypes";
import type { BrowserNav } from "$lib/protocol/generated/BrowserNav";
import type { TabKey } from "$lib/protocol/generated/TabKey";
export { DEFAULT_DEV_URL, defaultDevUrl, pageKey, urlPath };

export type BrowserLayout = "hidden" | "split" | "fullscreen";

export type PageStep = "back" | "forward" | "stop" | "reload";

class BrowserStore {
  get open(): boolean {
    return this.layout !== "hidden";
  }

  get url(): string {
    return browserView.read().url;
  }

  get nav(): BrowserNav {
    return browserView.read().nav;
  }

  get address(): string {
    return navAddress(browserView.read());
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

  private async update(tab: TabKey | null, args: Record<string, unknown>) {
    if (tab === null) return;
    await app.cmd("update_tab_browser", { tab, ...args });
  }

  concealPane(tab: TabKey | null = browserView.tab) {
    if (tab !== null) browserPresent(tab, null).catch(() => {});
  }

  async setLayout(layout: BrowserLayout, tab: TabKey | null = browserView.tab) {
    await this.update(tab, { layout });
  }

  async cycleLayout(tab: TabKey | null = browserView.tab) {
    if (tab === null) return;
    await app.cmd("cycle_tab_browser_layout", { tab });
  }

  toggleOpen() {
    void (this.layout === "hidden" ? this.setLayout("split") : this.setLayout("hidden"));
  }

  /** Persist tab URL. Pass `navigate: true` to also load it in the review webview. */
  async setUrl(next: string, opts?: { navigate?: boolean }, tab: TabKey | null = browserView.tab) {
    await this.update(tab, {
      url: next,
      navigate: opts?.navigate ?? false,
    });
  }

  async openUrl(url: string, layout: BrowserLayout = "split", tab: TabKey | null = browserView.tab) {
    await this.update(tab, { layout, url, navigate: true });
  }

  async navigate(input: string, tab: TabKey | null = browserView.tab) {
    if (tab === null) return;
    try {
      await app.cmd("browser_navigate", { tab, input }, { throwOnError: true });
    } catch (e) {
      throw (e as { cause?: unknown }).cause ?? e;
    }
  }

  async step(step: PageStep, tab: TabKey | null = browserView.tab) {
    if (tab === null) return;
    await app.cmd(`browser_${step}`, { tab });
  }

  async setAnnotateMode(v: boolean, tab: TabKey | null = browserView.tab) {
    await this.update(tab, { annotate: v });
  }

  async setShowAnnotationTooltips(v: boolean, tab: TabKey | null = browserView.tab) {
    await this.update(tab, { tooltips: v });
  }

  async setSplitRatio(r: number, tab: TabKey | null = browserView.tab) {
    await this.update(tab, { splitRatio: r });
  }
}

export const browser = new BrowserStore();
