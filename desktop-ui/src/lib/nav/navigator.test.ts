import { describe, expect, it } from "bun:test";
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
});
