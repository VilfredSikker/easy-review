import { describe, expect, it } from "bun:test";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import { BrowserViewAdapter, NO_BROWSER, NO_NAV, navAddress } from "./browserView";

const split = { url: "http://localhost:5173/", layout: "split" as const, split_ratio: 0.6, annotate_mode: true, show_tooltips: false, nav: NO_NAV, annotation_input_isolated: true };

function store() {
  const shown: string[] = [];
  const released: string[] = [];
  const id = (key: ResourceKey) => JSON.stringify(key);
  return {
    shown,
    released,
    get: (key: ResourceKey) =>
      id(key) === id({ kind: "view", tab: 12 })
        ? { key, version: 2, value: { kind: "view" as const, browser: split } }
        : undefined,
    show: (key: ResourceKey) => {
      shown.push(id(key));
      return () => released.push(id(key));
    },
  };
}

describe("BrowserViewAdapter", () => {
  it("reads the active tab's view and follows the active key", () => {
    const s = store();
    let active = 12;
    const queued: (() => void)[] = [];
    const view = new BrowserViewAdapter({
      store: s,
      snapshot: () => ({ browser: { ...split, url: "from the snapshot" } }),
      activeKey: () => active,
      later: (run) => queued.push(run),
    });
    expect(view.read()).toEqual(split);
    active = 11;
    expect(view.read()).toEqual(NO_BROWSER);
    for (const run of queued) run();
    expect(s.shown).toEqual(['{"kind":"view","tab":11}']);
    active = 12;
    view.read();
    queued.splice(0).at(-1)?.();
    expect(s.released).toEqual(['{"kind":"view","tab":11}']);
  });

  it("names the tab its last read painted until it reads again", () => {
    const s = store();
    let active: number | null = 12;
    const view = new BrowserViewAdapter({ store: s, activeKey: () => active, later: () => {} });
    expect(view.tab).toBe(12);
    view.read();
    active = 11;
    expect(view.tab).toBe(12);
    view.read();
    expect(view.tab).toBe(11);
    active = null;
    expect(view.tab).toBe(11);
  });
});

describe("the address", () => {
  it("shows the committed page while a new one loads, then the request, then the saved page", () => {
    const committed = "http://localhost:5173/spa.html#doc-id";
    const loading = {
      ...split,
      nav: { ...NO_NAV, loading: true, committed_url: committed, requested_url: "http://localhost:3000/x" },
    };
    expect(navAddress(loading)).toBe(committed);
    expect(navAddress({ ...split, nav: { ...NO_NAV, requested_url: "http://localhost:3000/x" } })).toBe(
      "http://localhost:3000/x",
    );
    expect(navAddress(split)).toBe("http://localhost:5173/");
  });

  it("follows the page's own same-origin location once loaded, where no observer reports it", () => {
    const committed = "http://localhost:5173/spa.html";
    const pushed = { ...split, url: "http://localhost:5173/spa.html?route=b", nav: { ...NO_NAV, committed_url: committed } };
    expect(navAddress(pushed)).toBe("http://localhost:5173/spa.html?route=b");
    expect(navAddress({ ...pushed, url: "http://localhost:3000/x" })).toBe(committed);
    expect(navAddress({ ...pushed, nav: { ...pushed.nav, loading: true } })).toBe(committed);
  });

  it("reads the newest version the store holds for the tab", () => {
    let held = { key: { kind: "view" as const, tab: 12 }, version: 2, value: { kind: "view" as const, browser: split } };
    const view = new BrowserViewAdapter({
      store: { get: () => held, show: () => () => {} },
      activeKey: () => 12,
      later: () => {},
    });
    expect(view.read().nav.document).toBe(0);
    held = {
      ...held,
      version: 3,
      value: { kind: "view", browser: { ...split, nav: { ...NO_NAV, document: 4, can_go_back: true } } },
    };
    expect(view.read().nav).toMatchObject({ document: 4, can_go_back: true });
  });
});
