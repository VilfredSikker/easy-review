import { describe, expect, it } from "bun:test";
import type { TabSummary } from "../pageTypes";
import { viewTabIdentity } from "./tabIdentity";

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
