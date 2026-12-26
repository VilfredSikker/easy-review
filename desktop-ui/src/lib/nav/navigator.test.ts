import { describe, expect, it } from "bun:test";
import type { TabRow } from "$lib/protocol/generated/TabRow";
import type { Tabs } from "$lib/protocol/generated/Tabs";
import { openTabAt } from "./navigator";
import { tabIdentity } from "./tabIdentity";
import { fakeHistory } from "./testSupport";
import type { AppRoute } from "./routes";

const LEDGER = "/home/dev/ledger|local_pr|41";

function visit(h: ReturnType<typeof fakeHistory>, route: AppRoute, identity?: string) {
  h.expecting(route);
  h.show(route);
  h.nav.record(route, identity);
}

async function leaves(h: ReturnType<typeof fakeHistory>) {
  await h.nav.leave();
  return h.gone.at(-1)?.url;
}

describe("Navigator", () => {
  it("reads the current route from the page", () => {
    const h = fakeHistory();
    h.show({ to: "diff", tab: 2, file: "src/a b.ts" });
    expect(h.nav.current).toEqual({ to: "diff", tab: 2, file: "src/a b.ts" });
  });

  it("goes with push by default and replace when asked, and preloads code", async () => {
    const h = fakeHistory();
    await h.nav.go({ to: "inbox" });
    await h.nav.go({ to: "welcome" }, { replace: true });
    await h.nav.preload({ to: "settings" });
    expect(h.gone).toEqual([
      { url: "/inbox", replace: false },
      { url: "/welcome", replace: true },
      { url: "preload /settings", replace: false },
    ]);
  });

  it("leaves an area to where the reader entered it, past page switches inside it", async () => {
    const h = fakeHistory();
    visit(h, { to: "diff", tab: 1 });
    visit(h, { to: "repo", project: "ledger", page: "overview" });
    visit(h, { to: "repo", project: "ledger", page: "architecture" });
    visit(h, { to: "repo", project: "ledger", page: "setup" });
    expect(await leaves(h)).toBe("/pr/1/diff");
  });

  it("unwinds nested areas without looping back", async () => {
    const h = fakeHistory();
    visit(h, { to: "tour", tab: 1 });
    visit(h, { to: "repo", project: "ledger", page: "memory" });
    visit(h, { to: "settings", section: "risk" });
    expect(await leaves(h)).toBe("/repo/ledger/memory");
    h.nav.record({ to: "repo", project: "ledger", page: "memory" });
    expect(await leaves(h)).toBe("/pr/1/tour");
  });

  it("keeps the first entry while the reader stays in the area", async () => {
    const h = fakeHistory();
    visit(h, { to: "overview", tab: 1 });
    visit(h, { to: "settings" });
    visit(h, { to: "settings", section: "risk" });
    expect(await leaves(h)).toBe("/pr/1/overview");
  });

  it("falls back to home when there is no entry, or the entry is another tab's page", async () => {
    const h = fakeHistory();
    visit(h, { to: "inbox" });
    expect(await leaves(h)).toBe("/");

    const other = fakeHistory();
    visit(other, { to: "diff", tab: 1 });
    visit(other, { to: "log", tab: 1 });
    visit(other, { to: "log", tab: 2 });
    expect(await leaves(other)).toBe("/");
  });

  it("does not leave a review page", async () => {
    const h = fakeHistory();
    visit(h, { to: "diff", tab: 1 });
    await h.nav.leave();
    expect(h.gone).toEqual([]);
  });

  it("remembers the last review page by identity, so a reopened tab with a new key returns to it", () => {
    const h = fakeHistory();
    expect(h.nav.lastPage(LEDGER)).toBe("overview");
    visit(h, { to: "diff", tab: 1 }, LEDGER);
    visit(h, { to: "log", tab: 1 }, LEDGER);
    visit(h, { to: "inbox" });
    expect(h.nav.lastPage(LEDGER)).toBe("diff");
    visit(h, { to: "tour", tab: 9 }, LEDGER);
    expect(h.nav.lastPage(LEDGER)).toBe("tour");
    expect(h.nav.lastPage("/home/dev/northwind|working|main")).toBe("overview");
  });

  it("remembers each project's last repo page", () => {
    const h = fakeHistory();
    expect(h.nav.lastRepoPage("ledger")).toBe("overview");
    visit(h, { to: "repo", project: "ledger", page: "activity" });
    visit(h, { to: "repo", project: "northwind", page: "setup" });
    visit(h, { to: "repo", project: "ledger" });
    expect(h.nav.lastRepoPage("ledger")).toBe("activity");
    expect(h.nav.lastRepoPage("northwind")).toBe("setup");
  });

  it("leaves to the active tab's last page when the tab the reader came from has closed", async () => {
    const row = (key: number): TabRow => ({
      key, kind: "local_pr", label: `ledger ${key}`, repo_root: "/home/dev/ledger", branch: "feature/invoices",
      pr_number: 40 + key, remote: "northwind/ledger", live_branch: null, change_token: "t",
    });
    let tabs: Tabs = { tabs: [row(1), row(2)], active: 1 };
    const h = fakeHistory(() => tabs);
    visit(h, { to: "diff", tab: 2 }, tabIdentity(row(2)));
    visit(h, { to: "tour", tab: 1 }, tabIdentity(row(1)));
    visit(h, { to: "settings" });
    tabs = { tabs: [row(2)], active: 2 };
    expect(await leaves(h)).toBe("/pr/2/diff");
  });

  it("builds a tab's route on its last review page, keeping the Log, Export or Agent output page", () => {
    const row: TabRow = {
      key: 3, kind: "branch", label: "northwind ledger", repo_root: "/northwind", branch: "ledger", pr_number: null,
      remote: null, live_branch: null, change_token: "t3",
    };
    const h = fakeHistory();
    visit(h, { to: "tour", tab: 3 }, tabIdentity(row));
    visit(h, { to: "settings" });
    expect(h.nav.tabRoute(row)).toEqual({ to: "tour", tab: 3 });
    visit(h, { to: "export", tab: 1 });
    expect(h.nav.tabRoute(row)).toEqual({ to: "export", tab: 3 });
  });

  it("opens a strip tab with a push to its last page, and stays put on the tab already shown", () => {
    const row = (key: number): TabRow => ({
      key, kind: "branch", label: `northwind ${key}`, repo_root: "/northwind", branch: `b${key}`, pr_number: null,
      remote: null, live_branch: null, change_token: "t",
    });
    const tabs: Tabs = { tabs: [row(1), row(2)], active: 1 };
    const h = fakeHistory(() => tabs);
    visit(h, { to: "diff", tab: 2 }, tabIdentity(row(2)));
    visit(h, { to: "settings" });
    openTabAt(h.nav, tabs, 1);
    expect(h.gone.at(-1)).toEqual({ url: "/pr/2/diff", replace: false });
    const before = h.gone.length;
    openTabAt(h.nav, tabs, 1);
    openTabAt(h.nav, tabs, 5);
    expect(h.gone.length).toBe(before);
  });
});
