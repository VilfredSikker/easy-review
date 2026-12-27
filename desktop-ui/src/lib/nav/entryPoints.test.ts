import { describe, expect, it } from "bun:test";
import type { Tabs } from "$lib/protocol/generated/Tabs";
import {
  leaveRepoHome,
  openActiveTab,
  openInbox,
  openRepoHome,
  openSettings,
  showPage,
  shownRepoProject,
  shownReviewPage,
  toggleInbox,
} from "./entryPoints";
import type { AppRoute } from "./routes";
import { fakeHistory } from "./testSupport";

const row = (key: number) => ({
  key,
  kind: "branch" as const,
  label: "northwind ledger",
  repo_root: "/northwind",
  branch: `ledger${key}`,
  pr_number: null,
  remote: null,
  live_branch: null,
  change_token: `t${key}`,
});

function start(at: AppRoute, active = 1, viewTour = true) {
  const tabs: Tabs = { active, tabs: [row(1), row(2), row(3)] };
  const h = fakeHistory(() => tabs, () => ({ viewTour }));
  h.show(at);
  return h;
}

describe("shownReviewPage", () => {
  it("names the review page the URL shows, and nothing elsewhere", () => {
    expect(shownReviewPage({ to: "tour", tab: 2 })).toBe("tour");
    expect(shownReviewPage({ to: "log", tab: 2 })).toBeNull();
    expect(shownReviewPage({ to: "inbox" })).toBeNull();
    expect(shownReviewPage(null)).toBeNull();
  });
});

describe("showPage", () => {
  it("pushes each page of the shown tab, and not the one already shown", async () => {
    const h = start({ to: "overview", tab: 2 });
    await showPage(h.nav, "tour");
    h.show({ to: "tour", tab: 2 });
    await showPage(h.nav, "tour");
    await showPage(h.nav, "export");
    expect(h.gone).toEqual([
      { url: "/pr/2/tour", replace: false },
      { url: "/pr/2/export", replace: false },
    ]);
  });

  it("opens the active tab's page from Settings and the Inbox", async () => {
    for (const to of ["settings", "inbox"] as const) {
      const h = start({ to }, 3);
      await showPage(h.nav, "agent-output");
      expect(h.gone).toEqual([{ url: "/pr/3/agent-output", replace: false }]);
    }
  });

  it("leaves Repo Home for the active tab's page", async () => {
    const h = start({ to: "repo", project: "ledger", page: "overview" }, 1);
    await showPage(h.nav, "log");
    expect(h.gone).toEqual([{ url: "/pr/1/log", replace: false }]);
  });

  it("does not open a page the features turned off", async () => {
    const h = start({ to: "overview", tab: 2 }, 2, false);
    await showPage(h.nav, "tour");
    await showPage(h.nav, "diff");
    expect(h.gone).toEqual([{ url: "/pr/2/diff", replace: false }]);
  });

  it("does nothing from the welcome page", async () => {
    const h = start({ to: "welcome" });
    await showPage(h.nav, "diff");
    expect(h.gone).toEqual([]);
  });
});

describe("openActiveTab", () => {
  it("opens the active tab on its Overview first, and on its last page after", async () => {
    const h = start({ to: "inbox" }, 2);
    await openActiveTab(h.nav);
    h.nav.record({ to: "diff", tab: 2 }, "/northwind|branch|ledger2");
    await openActiveTab(h.nav);
    expect(h.gone.map((g) => g.url)).toEqual(["/pr/2/overview", "/pr/2/diff"]);
  });
});

describe("openSettings", () => {
  it("pushes Settings, and replaces a section change on Settings", async () => {
    const h = start({ to: "diff", tab: 1 });
    await openSettings(h.nav, "risk-rules");
    h.show({ to: "settings", section: "risk-rules" });
    await openSettings(h.nav, "display");
    expect(h.gone).toEqual([
      { url: "/settings/risk-rules", replace: false },
      { url: "/settings/display", replace: true },
    ]);
  });
});

describe("the Inbox", () => {
  it("opens once", async () => {
    const h = start({ to: "overview", tab: 1 });
    await openInbox(h.nav);
    h.show({ to: "inbox" });
    await openInbox(h.nav);
    expect(h.gone).toEqual([{ url: "/inbox", replace: false }]);
  });

  it("closes on a second toggle for the page it was opened from", async () => {
    const h = start({ to: "diff", tab: 1 });
    h.nav.record({ to: "diff", tab: 1 });
    await toggleInbox(h.nav);
    h.show({ to: "inbox" });
    h.nav.record({ to: "inbox" });
    await toggleInbox(h.nav);
    expect(h.gone.map((g) => g.url)).toEqual(["/inbox", "/pr/1/diff"]);
  });
});

describe("Repo Home entry points", () => {
  it("opens a project's Repo Home once, and names the project it shows", async () => {
    const h = start({ to: "overview", tab: 1 });
    expect(shownRepoProject(h.nav.current)).toBeNull();
    await openRepoHome(h.nav, "ledger");
    expect(h.gone).toEqual([{ url: "/repo/ledger", replace: false }]);
    h.show({ to: "repo", project: "ledger", page: "memory" });
    expect(shownRepoProject(h.nav.current)).toBe("ledger");
    await openRepoHome(h.nav, "ledger");
    expect(h.gone).toHaveLength(1);
    await openRepoHome(h.nav, "invoices");
    expect(h.gone.at(-1)).toEqual({ url: "/repo/invoices", replace: false });
  });

  it("leaves Repo Home for the route it was entered from, and does nothing elsewhere", async () => {
    const h = start({ to: "diff", tab: 2 }, 2);
    h.nav.record({ to: "diff", tab: 2 }, "/northwind|branch|ledger2");
    await leaveRepoHome(h.nav);
    expect(h.gone).toEqual([]);
    const home = { to: "repo", project: "ledger", page: "overview" } as const;
    h.show(home);
    h.nav.record(home);
    await leaveRepoHome(h.nav);
    expect(h.gone).toEqual([{ url: "/pr/2/diff", replace: false }]);
  });
});
