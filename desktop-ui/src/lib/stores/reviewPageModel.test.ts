import { describe, expect, it } from "bun:test";
import type { PageView, TabSummary } from "../pageTypes";
import {
  ReviewPageMemory,
  ReviewPageSwitch,
  SETTLED_ASK_GRACE_MS,
  currentReviewPage,
  type ModeAsk,
  reviewLayers,
  reviewPageAvailable,
  reviewPageTabKey,
  setModeArgsFor,
} from "./reviewPageModel";

type ModeSnap = Parameters<typeof setModeArgsFor>[1];

function snap(over: Partial<ModeSnap> = {}): ModeSnap {
  return {
    mode: "branch",
    tour: undefined,
    features: undefined,
    detected_pr_number: null,
    tabs: [],
    active_tab: 0,
    branch: "",
    github: null,
    pr: null,
    ...over,
  } as ModeSnap;
}

function tour(scope: "pr" | "branch"): PageView["tour"] {
  return { available: true, fresh: true, scope, title: "", overviewMarkdown: "", pillars: [] };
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

describe("currentReviewPage", () => {
  it("reads Overview from the main view and Tour/Diff from the engine mode", () => {
    expect(currentReviewPage("overview", "tour")).toBe("overview");
    expect(currentReviewPage("diff", "tour")).toBe("tour");
    expect(currentReviewPage("diff", "history")).toBe("diff");
    expect(currentReviewPage("diff", undefined)).toBe("diff");
  });

  it("names the page waited for over the painted mode under the diff view only", () => {
    expect(currentReviewPage("diff", "tour", "diff")).toBe("diff");
    expect(currentReviewPage("diff", "branch", "tour")).toBe("tour");
    expect(currentReviewPage("overview", "branch", "tour")).toBe("overview");
  });

  it("is null while another main view replaces the review", () => {
    expect(currentReviewPage("settings", "branch")).toBeNull();
    expect(currentReviewPage("inbox", "tour")).toBeNull();
    expect(currentReviewPage("export-review", "branch")).toBeNull();
  });
});

describe("setModeArgsFor", () => {
  it("enters the tour once", () => {
    expect(setModeArgsFor("tour", snap({ mode: "branch" }))).toEqual({ mode: "tour" });
    expect(setModeArgsFor("tour", snap({ mode: "tour" }))).toBeNull();
  });

  it("leaves a PR tour for the PR diff, carrying the PR number", () => {
    expect(
      setModeArgsFor("diff", snap({ mode: "tour", tour: tour("pr"), detected_pr_number: 42 })),
    ).toEqual({ mode: "pr_diff", prNumber: 42 });
  });

  it("leaves a branch tour for the branch diff", () => {
    expect(setModeArgsFor("diff", snap({ mode: "tour", tour: tour("branch") }))).toEqual({ mode: "branch" });
  });

  it("does not touch a diff mode that is already showing a diff", () => {
    expect(setModeArgsFor("diff", snap({ mode: "staged" }))).toBeNull();
  });

  it("never changes the mode for the Overview", () => {
    expect(setModeArgsFor("overview", snap({ mode: "tour", tour: tour("pr") }))).toBeNull();
  });
});

describe("reviewPageAvailable", () => {
  it("hides Tour only when the view is disabled", () => {
    const off = snap({ features: { viewTour: false } as ModeSnap["features"] });
    expect(reviewPageAvailable("tour", off.features)).toBe(false);
    expect(reviewPageAvailable("diff", off.features)).toBe(true);
    expect(reviewPageAvailable("tour", snap().features)).toBe(true);
    expect(reviewPageAvailable("tour", null)).toBe(true);
  });

  it("hides Overview until a page that renders it has registered", () => {
    expect(reviewPageAvailable("overview", snap().features)).toBe(false);
    expect(reviewPageAvailable("overview", snap().features, true)).toBe(true);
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

describe("ReviewPageMemory", () => {
  it("opens a tab on its first visit on the Overview", () => {
    const m = new ReviewPageMemory();
    expect(m.follow("a", "diff")).toBe("overview");
    expect(m.follow("b", "diff")).toBe("overview");
  });

  it("keeps Diff for a first visit while the Overview is unavailable, then defaults later", () => {
    const m = new ReviewPageMemory();
    expect(m.follow("a", "diff", false)).toBeNull();
    expect(m.follow("b", "diff", false)).toBeNull();
    expect(m.follow("c", "diff", true)).toBe("overview");
  });

  it("restores the page a visited tab was left on", () => {
    const m = new ReviewPageMemory();
    m.follow("a", "overview");
    // Reader moves to Diff on a, then opens b and leaves it on Overview.
    expect(m.follow("b", "diff")).toBe("overview");
    expect(m.follow("a", "overview")).toBe("diff");
    expect(m.follow("b", "diff")).toBe("overview");
  });

  it("does not bring the Overview back once a tab is left on Tour or Diff", () => {
    const m = new ReviewPageMemory();
    m.follow("a", "overview");
    expect(m.follow("b", "overview")).toBeNull();
    // Reader switches b to Diff, then goes back to a and returns to b.
    expect(m.follow("a", "diff")).toBe("overview");
    expect(m.follow("b", "overview")).toBe("diff");
  });

  it("leaves a non-review main view open across tab switches", () => {
    const m = new ReviewPageMemory();
    m.follow("a", "overview");
    expect(m.follow("b", "settings")).toBeNull();
    expect(m.follow("a", "inbox")).toBeNull();
  });

  it("does nothing while the tab stays the same", () => {
    const m = new ReviewPageMemory();
    m.follow("a", "overview");
    expect(m.follow("a", "diff")).toBeNull();
  });
});

describe("reviewLayers", () => {
  it("keeps the diff mounted under the Overview", () => {
    expect(reviewLayers("overview", false)).toEqual({ diff: "hidden", overview: "shown", waiting: false });
    expect(reviewLayers("overview", true)).toEqual({ diff: "hidden", overview: "shown", waiting: false });
  });

  it("mounts the Overview behind the diff only once it has been visited", () => {
    expect(reviewLayers("diff", false)).toEqual({ diff: "shown", overview: "absent", waiting: false });
    expect(reviewLayers("diff", true)).toEqual({ diff: "shown", overview: "hidden", waiting: false });
  });

  it("hides the diff while the asked page has not painted", () => {
    expect(reviewLayers("diff", true, true)).toEqual({ diff: "hidden", overview: "hidden", waiting: true });
    expect(reviewLayers("overview", true, true)).toEqual({ diff: "hidden", overview: "shown", waiting: false });
  });

  it("unmounts both under a page that replaces the review", () => {
    for (const view of ["settings", "inbox", "export-review", "agent-output"] as const) {
      expect(reviewLayers(view, true)).toEqual({ diff: "absent", overview: "absent", waiting: false });
    }
  });
});

describe("ReviewPageSwitch", () => {
  function harness(start: ModeSnap) {
    let shown: ModeSnap = start;
    let held: ModeAsk | null = null;
    const sent: unknown[] = [];
    const landing: { resolve: () => void; reject: (e: Error) => void }[] = [];
    const timers: (() => void)[] = [];
    const views: string[] = [];
    const pages = new ReviewPageSwitch({
      snap: () => shown,
      setMainView: (view) => views.push(view),
      setMode: (args) => {
        sent.push(args);
        return new Promise<void>((resolve, reject) => landing.push({ resolve, reject }));
      },
      ask: {
        get: () => held,
        set: (ask) => {
          held = ask;
        },
      },
      later: (ms, run) => {
        expect(ms).toBe(SETTLED_ASK_GRACE_MS);
        timers.push(run);
      },
    });
    const flush = async () => {
      await Promise.resolve();
      await Promise.resolve();
    };
    return {
      pages,
      sent,
      views,
      waiting: () => pages.waitingFor(shown),
      paint: (over: Partial<ModeSnap>) => {
        shown = { ...shown, ...over };
      },
      land: async () => {
        landing.shift()?.resolve();
        await flush();
      },
      fail: async () => {
        landing.shift()?.reject(new Error("set_mode refused"));
        await flush();
      },
      expire: () => {
        for (const run of timers.splice(0)) run();
      },
    };
  }

  it("leaves a tour that has not painted yet when 3 follows 2 and 1", () => {
    const h = harness(snap({ mode: "branch", tour: tour("branch") }));
    h.pages.show("diff");
    h.pages.show("tour");
    h.pages.show("overview");
    h.pages.show("diff");
    expect(h.views).toEqual(["diff", "diff", "overview", "diff"]);
    expect(h.sent).toEqual([{ mode: "tour" }, { mode: "branch" }]);
  });

  it("enters the tour again while the way back to the diff is in flight", async () => {
    const h = harness(snap({ mode: "branch", tour: tour("branch") }));
    h.pages.show("tour");
    h.paint({ mode: "tour" });
    await h.land();
    h.pages.show("diff");
    h.pages.show("tour");
    expect(h.sent).toEqual([{ mode: "tour" }, { mode: "branch" }, { mode: "tour" }]);
  });

  it("leaves an unpainted PR tour for the PR diff", () => {
    const h = harness(snap({ mode: "pr", tour: tour("pr"), detected_pr_number: 42 }));
    h.pages.show("tour");
    h.pages.show("diff");
    expect(h.sent).toEqual([{ mode: "tour" }, { mode: "pr_diff", prNumber: 42 }]);
  });

  it("reads the painted mode once the switch has landed", async () => {
    const h = harness(snap({ mode: "branch", tour: tour("branch") }));
    h.pages.show("tour");
    h.paint({ mode: "tour" });
    await h.land();
    h.pages.show("tour");
    expect(h.sent).toEqual([{ mode: "tour" }]);
  });

  it("reads its own ask over another writer's mode until the ask settles", async () => {
    const h = harness(snap({ mode: "branch", tour: tour("branch") }));
    h.pages.show("tour");
    h.paint({ mode: "staged" });
    h.pages.show("tour");
    expect(h.sent).toEqual([{ mode: "tour" }]);
    await h.land();
    h.pages.show("tour");
    expect(h.sent).toEqual([{ mode: "tour" }, { mode: "tour" }]);
  });

  it("keeps an ask on the tab it was made on", () => {
    const h = harness(snap({ mode: "branch", tour: tour("branch"), tabs: [tab({ is_active: true })] }));
    h.pages.show("tour");
    h.paint({ tabs: [tab({ branch: "ledger", is_active: true })] });
    h.pages.show("diff");
    expect(h.sent).toEqual([{ mode: "tour" }]);
  });

  it("waits for the asked page until its mode is painted", async () => {
    const h = harness(snap({ mode: "tour", tour: tour("branch") }));
    h.pages.show("overview");
    expect(h.waiting()).toBeNull();
    h.pages.show("diff");
    expect(h.waiting()).toBe("diff");
    await h.land();
    expect(h.waiting()).toBe("diff");
    h.paint({ mode: "branch" });
    expect(h.waiting()).toBeNull();
  });

  it("waits for nothing when the painted mode already fits the page", () => {
    const h = harness(snap({ mode: "branch", tour: tour("branch") }));
    h.pages.show("overview");
    h.pages.show("diff");
    expect(h.sent).toEqual([]);
    expect(h.waiting()).toBeNull();
  });

  it("follows the latest ask while two are in flight", () => {
    const h = harness(snap({ mode: "branch", tour: tour("branch") }));
    h.pages.show("tour");
    expect(h.waiting()).toBe("tour");
    h.pages.show("diff");
    expect(h.waiting()).toBeNull();
    h.pages.show("tour");
    expect(h.waiting()).toBe("tour");
  });

  it("stops waiting when the ask fails", async () => {
    const h = harness(snap({ mode: "branch", tour: tour("branch") }));
    h.pages.show("tour");
    await h.fail();
    expect(h.waiting()).toBeNull();
    h.pages.show("tour");
    expect(h.sent).toEqual([{ mode: "tour" }, { mode: "tour" }]);
  });

  it("stops waiting a while after a landed ask that never paints", async () => {
    const h = harness(snap({ mode: "branch", tour: tour("branch") }));
    h.pages.show("tour");
    await h.land();
    expect(h.waiting()).toBe("tour");
    h.expire();
    expect(h.waiting()).toBeNull();
  });

  it("leaves a landed tour that has not painted yet when 3 follows", async () => {
    const h = harness(snap({ mode: "branch", tour: tour("branch") }));
    h.pages.show("tour");
    await h.land();
    h.pages.show("diff");
    expect(h.sent).toEqual([{ mode: "tour" }, { mode: "branch" }]);
  });

  it("forgets the ask on another tab", () => {
    const h = harness(snap({ mode: "branch", tour: tour("branch"), tabs: [tab({ is_active: true })] }));
    h.pages.show("tour");
    h.paint({ tabs: [tab({ branch: "ledger", is_active: true })] });
    expect(h.waiting()).toBeNull();
  });
});
