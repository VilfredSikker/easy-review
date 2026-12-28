import { describe, expect, it } from "bun:test";
import { exec, parse_route_id, resolve_route } from "../../../node_modules/@sveltejs/kit/src/utils/routing.js";
import { decode_pathname } from "../../../node_modules/@sveltejs/kit/src/utils/url.js";
import { href, parseRoute, reviewPageAvailable, routeIdOf, routeIsFullScreen, routeShowsBrowser, type AppRoute, type RepoPage, type TabPage } from "./routes";

const TAB_PAGES: TabPage[] = ["overview", "tour", "diff", "log", "export", "agent-output"];
const REPO_PAGES: RepoPage[] = ["overview", "architecture", "knowledge", "memory", "analytics", "activity", "setup"];
const AWKWARD = "src/north wind/#1 ledger?/100%/a+b&c=d %41.ts";
const PROJECT = "/home/dev/north wind/ledger#2?%";

const variants: AppRoute[] = [
  { to: "home" },
  { to: "welcome" },
  { to: "inbox" },
  { to: "settings" },
  { to: "settings", section: "risk rules" },
  ...TAB_PAGES.map((to): AppRoute => ({ to, tab: 7 })),
  { to: "diff", tab: 7, file: AWKWARD },
  { to: "tour", tab: 7, pillar: "billing #2 & %" },
  { to: "overview", tab: 7, section: "diagrams" },
  { to: "repo", project: PROJECT },
  ...REPO_PAGES.map((page): AppRoute => ({ to: "repo", project: "northwind/ledger", page })),
  { to: "repo", project: PROJECT, page: "architecture", part: AWKWARD },
  { to: "repo", project: PROJECT, page: "knowledge", doc: AWKWARD },
  { to: "repo", project: PROJECT, page: "analytics", range: "30" },
  { to: "repo", project: PROJECT, page: "activity", trigger: "automatic", area: "map", run: "run-1" },
  { to: "repo", project: PROJECT, page: "knowledge", doc: "storage-layer", filter: "aging" },
  { to: "repo", project: PROJECT, page: "memory", show: "rejected" },
  {
    to: "repo",
    project: PROJECT,
    page: "architecture",
    part: "x-svc-stripe",
    edge: "mobile>x-svc-stripe",
    trace: "down",
    open: "ledger-core",
    lens: "pr",
    pr: "421",
    hide: "Front ends,Outside systems",
    only: "port_bypass",
    q: "ledger & #2",
    full: "1",
  },
];

function visit(path: string, routeId: string) {
  const url = new URL(path, "http://app.test");
  const { pattern, params } = parse_route_id(routeId);
  const match = pattern.exec(decode_pathname(url.pathname));
  if (!match) throw new Error(`${path} does not match ${routeId}`);
  return parseRoute({ routeId, params: exec(match, params, {}) ?? {}, url });
}

describe("route round trip", () => {
  it("parses every built href back to the route it came from", () => {
    for (const route of variants) {
      expect(visit(href(route, resolve_route), routeIdOf(route))).toEqual(route);
    }
  });

  it("builds readable paths", () => {
    expect(href({ to: "home" }, resolve_route)).toBe("/");
    expect(href({ to: "diff", tab: 3 }, resolve_route)).toBe("/pr/3/diff");
    expect(href({ to: "overview", tab: 3, section: "branch" }, resolve_route)).toBe("/pr/3/overview?section=branch");
    expect(href({ to: "settings" }, resolve_route)).toBe("/settings");
    expect(href({ to: "repo", project: "northwind/ledger", page: "setup" }, resolve_route)).toBe(
      "/repo/northwind%2Fledger/setup",
    );
  });

  it("writes the filter for the knowledge page only", () => {
    expect(href({ to: "repo", project: "ledger", page: "memory", filter: "aging" }, resolve_route)).toBe("/repo/ledger/memory");
  });

  it("writes the map's params for the architecture page only", () => {
    expect(href({ to: "repo", project: "ledger", page: "knowledge", lens: "pr", q: "web" }, resolve_route)).toBe("/repo/ledger/knowledge");
    expect(href({ to: "repo", project: "ledger", page: "architecture", part: "api", lens: "pr", pr: "421" }, resolve_route)).toBe(
      "/repo/ledger/architecture/api?lens=pr&pr=421",
    );
  });

  it("is null for a route the app does not know and for a bad tab", () => {
    const url = new URL("http://app.test/");
    expect(parseRoute({ routeId: null, params: {}, url })).toBeNull();
    expect(parseRoute({ routeId: "/spike/pr/[tab]", params: { tab: "1" }, url })).toBeNull();
    expect(parseRoute({ routeId: "/pr/[tab]/log", params: { tab: "x" }, url })).toBeNull();
  });
});

describe("reviewPageAvailable", () => {
  it("hides Tour only when the view is disabled", () => {
    expect(reviewPageAvailable("tour", { viewTour: false })).toBe(false);
    expect(reviewPageAvailable("diff", { viewTour: false })).toBe(true);
    expect(reviewPageAvailable("tour", undefined)).toBe(true);
    expect(reviewPageAvailable("tour", null)).toBe(true);
  });

  it("always offers the Overview, which is a page of its own", () => {
    expect(reviewPageAvailable("overview", null)).toBe(true);
  });
});

describe("routeIsFullScreen", () => {
  it("holds only for the architecture page with full=1", () => {
    expect(routeIsFullScreen({ to: "repo", project: "ledger", page: "architecture", full: "1" })).toBe(true);
    expect(routeIsFullScreen({ to: "repo", project: "ledger", page: "architecture" })).toBe(false);
    expect(routeIsFullScreen({ to: "repo", project: "ledger", page: "knowledge", full: "1" })).toBe(false);
    expect(routeIsFullScreen({ to: "inbox" })).toBe(false);
    expect(routeIsFullScreen(null)).toBe(false);
  });
});

describe("routeShowsBrowser", () => {
  it("shows the browser beside every shell route but Settings", () => {
    expect(routeShowsBrowser({ to: "diff", tab: 1 })).toBe(true);
    expect(routeShowsBrowser({ to: "inbox" })).toBe(true);
    expect(routeShowsBrowser({ to: "settings" })).toBe(false);
    expect(routeShowsBrowser(null)).toBe(false);
  });
});
