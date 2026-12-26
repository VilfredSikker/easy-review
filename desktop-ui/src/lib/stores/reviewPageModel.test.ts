import { describe, expect, it } from "bun:test";
import type { FeatureFlagsView, TabSummary } from "../pageTypes";
import { reviewPageAvailable, reviewPageTabKey } from "./reviewPageModel";

type Features = Pick<FeatureFlagsView, "viewTour"> | undefined;

function snap(over: { features?: Features } = {}): { features: Features } {
  return { features: undefined, ...over };
}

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

describe("reviewPageAvailable", () => {
  it("hides Tour only when the view is disabled", () => {
    const off = snap({ features: { viewTour: false } });
    expect(reviewPageAvailable("tour", off.features)).toBe(false);
    expect(reviewPageAvailable("diff", off.features)).toBe(true);
    expect(reviewPageAvailable("tour", snap().features)).toBe(true);
    expect(reviewPageAvailable("tour", null)).toBe(true);
  });

  it("always offers the Overview, which is a page of its own", () => {
    expect(reviewPageAvailable("overview", snap().features)).toBe(true);
    expect(reviewPageAvailable("overview", null)).toBe(true);
  });
});

describe("reviewPageTabKey", () => {
  it("ignores idx so reordering keeps the key", () => {
    const a = reviewPageTabKey({ tabs: [tab({ idx: 0, is_active: true })], active_tab: 0 });
    const b = reviewPageTabKey({ tabs: [tab({ idx: 0 }), tab({ idx: 1, is_active: true })], active_tab: 1 });
    expect(a).toBe(b);
  });

  it("keys a PR tab by its number", () => {
    expect(
      reviewPageTabKey({ tabs: [tab({ kind: "remote_pr", pr_number: 7, is_active: true })], active_tab: 0 }),
    ).toBe("/repo|remote_pr|7");
  });

  it("is null without an active tab", () => {
    expect(reviewPageTabKey(null)).toBeNull();
    expect(reviewPageTabKey({ tabs: [], active_tab: 0 })).toBeNull();
  });
});
