import { describe, expect, it } from "bun:test";
import type { TabRow } from "$lib/protocol/generated/TabRow";
import type { TabSummary } from "../pageTypes";
import { tabsFromResource } from "../stores/tabsAdapter";
import { tabIdentity, viewTabIdentity } from "./tabIdentity";

function tab(over: Partial<TabSummary>): TabSummary {
  return {
    idx: 0,
    label: "",
    kind: "local_branch",
    branch: "feat",
    pr_number: null,
    remote: null,
    repo_root: "/repo",
    is_active: false,
    change_token: "",
    ...over,
  };
}

describe("viewTabIdentity", () => {
  it("ignores idx so reordering keeps the key", () => {
    const a = viewTabIdentity({ tabs: [tab({ idx: 0, is_active: true })], active_tab: 0 });
    const b = viewTabIdentity({ tabs: [tab({ idx: 0 }), tab({ idx: 1, is_active: true })], active_tab: 1 });
    expect(a).toBe(b);
  });

  it("keys a PR tab by its number", () => {
    expect(
      viewTabIdentity({ tabs: [tab({ kind: "remote_pr", pr_number: 7, is_active: true })], active_tab: 0 }),
    ).toBe("/repo|remote_pr|7");
  });

  it("is null without an active tab", () => {
    expect(viewTabIdentity(null)).toBeNull();
    expect(viewTabIdentity({ tabs: [], active_tab: 0 })).toBeNull();
  });
});

describe("tabIdentity", () => {
  const localPr: TabRow = {
    key: 4,
    kind: "local_pr",
    label: "northwind ledger #12",
    repo_root: "/northwind",
    branch: "posting",
    pr_number: 12,
    remote: "northwind/ledger",
    live_branch: null,
    change_token: "t4",
  };

  it("agrees with viewTabIdentity on a local PR tab, which the tabs adapter folds into a branch", () => {
    const view = tabsFromResource({ active: 4, tabs: [localPr] });
    const fromView = viewTabIdentity({ tabs: view.tabs, active_tab: view.active });
    expect(fromView).toBe(tabIdentity(localPr));
    expect(tabIdentity(localPr)).toBe("/northwind|local_branch|12");
  });
});
