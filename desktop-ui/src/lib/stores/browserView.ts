import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { BrowserNav } from "$lib/protocol/generated/BrowserNav";
import type { Browser } from "$lib/pageTypes";
import type { ResourceStore } from "./resourceStore";

export const NO_NAV: BrowserNav = {
  generation: 0,
  navigation: 0,
  document: 0,
  requested_url: null,
  committed_url: null,
  title: null,
  loading: false,
  can_go_back: false,
  can_go_forward: false,
  failure: null,
  opened_externally: null,
  popups_opened: 0,
};

export const NO_BROWSER: Browser = {
  url: "",
  layout: "hidden",
  split_ratio: 0.45,
  annotate_mode: false,
  show_tooltips: false,
  nav: NO_NAV,
  annotation_input_isolated: false,
  draft: null,
};

function origin(url: string): string | null {
  try {
    return new URL(url).origin;
  } catch {
    return null;
  }
}

export function navAddress(browser: Browser): string {
  const { committed_url: committed, requested_url: requested, loading } = browser.nav;
  if (committed !== null && !loading && origin(browser.url) !== null && origin(browser.url) === origin(committed)) {
    return browser.url;
  }
  return committed ?? requested ?? browser.url;
}

export function viewKey(tab: TabKey): ResourceKey {
  return { kind: "view", tab };
}

interface BrowserViewDeps {
  store: Pick<ResourceStore, "get" | "show">;
  activeKey: () => TabKey | null;
  /**
   * Runs a show or a release after the read that asked for it, since a read
   * may happen while the page renders and a release drops a held value.
   */
  later?: (run: () => void) => void;
}

export class BrowserViewAdapter {
  private shownTab: TabKey | null = null;
  private release: (() => void) | null = null;

  constructor(private readonly deps: BrowserViewDeps) {}

  get tab(): TabKey | null {
    return this.shownTab ?? this.deps.activeKey();
  }

  read(): Browser {
    const tab = this.deps.activeKey();
    if (tab === null) return NO_BROWSER;
    if (tab !== this.shownTab) this.follow(tab);
    const held = this.deps.store.get(viewKey(tab))?.value;
    return held?.kind === "view" ? held.browser : NO_BROWSER;
  }

  private follow(tab: TabKey): void {
    this.shownTab = tab;
    const before = this.release;
    const later = this.deps.later ?? queueMicrotask;
    this.release = null;
    later(() => {
      before?.();
      if (this.shownTab === tab && this.release === null) this.release = this.deps.store.show(viewKey(tab));
    });
  }
}
