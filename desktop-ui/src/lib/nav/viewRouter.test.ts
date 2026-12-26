import { describe, expect, it } from "bun:test";
import type { AppRoute } from "./routes";
import { fakeHistory } from "./testSupport";
import { createViewRouter, pageOfView, routeShowsBrowser, viewOfRoute } from "./viewRouter";

function start(at: AppRoute, { active = 1, pending = null as number | null, tour = false } = {}) {
  const h = fakeHistory();
  h.show(at);
  const router = createViewRouter({
    nav: h.nav,
    activeTab: () => active,
    inTour: () => tour,
    pendingSelect: () => pending,
  });
  return { h, router };
}

describe("viewOfRoute and pageOfView", () => {
  it("maps each tab page to the view the review block draws, and back", () => {
    expect(viewOfRoute({ to: "tour", tab: 1 })).toBe("diff");
    expect(viewOfRoute({ to: "export", tab: 1 })).toBe("export-review");
    expect(viewOfRoute({ to: "settings" })).toBe("settings");
    expect(viewOfRoute({ to: "welcome" })).toBeNull();
    expect(pageOfView("export-review", undefined, false)).toBe("export");
    expect(pageOfView("diff", undefined, true)).toBe("tour");
    expect(pageOfView("diff", "diff", true)).toBe("diff");
    expect(pageOfView("inbox", undefined, false)).toBeNull();
  });

  it("shows the browser beside every shell route but Settings", () => {
    expect(routeShowsBrowser({ to: "diff", tab: 1 })).toBe(true);
    expect(routeShowsBrowser({ to: "inbox" })).toBe(true);
    expect(routeShowsBrowser({ to: "settings" })).toBe(false);
    expect(routeShowsBrowser(null)).toBe(false);
  });
});

describe("createViewRouter", () => {
  it("pushes Settings, and replaces a section change on Settings", async () => {
    const { h, router } = start({ to: "diff", tab: 1 });
    router.open("settings", "risk-rules");
    expect(h.gone.at(-1)).toEqual({ url: "/settings/risk-rules", replace: false });
    h.show({ to: "settings", section: "risk-rules" });
    router.open("settings", "display");
    expect(h.gone.at(-1)).toEqual({ url: "/settings/display", replace: true });
  });

  it("opens the Inbox once", () => {
    const { h, router } = start({ to: "overview", tab: 1 });
    router.open("inbox");
    h.show({ to: "inbox" });
    router.open("inbox");
    expect(h.gone).toEqual([{ url: "/inbox", replace: false }]);
  });

  it("keeps the URL's page on the review view without a history step", () => {
    const { h, router } = start({ to: "overview", tab: 2 });
    router.show("diff", "tour");
    expect(h.gone).toEqual([{ url: "/pr/2/tour", replace: true }]);
  });

  it("pushes the Log, Export and Agent output pages, and a review page from them", () => {
    const { h, router } = start({ to: "diff", tab: 2 });
    router.show("export-review");
    expect(h.gone).toEqual([{ url: "/pr/2/export", replace: false }]);
    const log = start({ to: "log", tab: 2 });
    log.router.show("diff", "diff");
    expect(log.h.gone).toEqual([{ url: "/pr/2/diff", replace: false }]);
  });

  it("does not touch the URL while a tab select is pending or the page already matches", () => {
    const pending = start({ to: "overview", tab: 2 }, { pending: 2 });
    pending.router.show("log");
    expect(pending.h.gone).toEqual([]);
    const same = start({ to: "log", tab: 2 });
    same.router.show("log");
    expect(same.h.gone).toEqual([]);
  });

  it("leaves an area for the active tab's page when a review view is asked for", () => {
    const { h, router } = start({ to: "inbox" }, { active: 3 });
    router.show("overview");
    expect(h.gone).toEqual([{ url: "/pr/3/overview", replace: false }]);
  });

  it("leaves Settings for the route it was entered from", async () => {
    const { h, router } = start({ to: "diff", tab: 1 });
    h.nav.record({ to: "diff", tab: 1 });
    h.show({ to: "settings" });
    h.nav.record({ to: "settings" });
    router.leave();
    await Promise.resolve();
    expect(h.gone.at(-1)).toEqual({ url: "/pr/1/diff", replace: false });
  });
});

describe("Repo Home through the router", () => {
  it("opens a project's Repo Home once, and names the project it shows", () => {
    const { h, router } = start({ to: "overview", tab: 1 });
    expect(router.repoProject()).toBeNull();
    router.openRepo("ledger");
    expect(h.gone).toEqual([{ url: "/repo/ledger", replace: false }]);
    h.show({ to: "repo", project: "ledger", page: "memory" });
    expect(router.repoProject()).toBe("ledger");
    router.openRepo("ledger");
    expect(h.gone).toHaveLength(1);
    router.openRepo("invoices");
    expect(h.gone.at(-1)).toEqual({ url: "/repo/invoices", replace: false });
  });

  it("leaves Repo Home for the active tab's page when a review view is asked for", () => {
    const { h, router } = start({ to: "repo", project: "ledger", page: "overview" }, { active: 1 });
    router.show("log");
    expect(h.gone).toEqual([{ url: "/pr/1/log", replace: false }]);
  });
});
