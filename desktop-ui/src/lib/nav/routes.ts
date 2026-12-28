import type { TabKey } from "$lib/protocol/generated/TabKey";

export type ReviewPageName = "overview" | "tour" | "diff";
export type TabPage = ReviewPageName | "log" | "export" | "agent-output";
export type RepoPage = "overview" | "architecture" | "knowledge" | "memory" | "analytics" | "activity" | "setup";

export interface OverviewRoute {
  to: "overview";
  tab: TabKey;
  section?: string;
}

export interface PageRoute {
  to: Exclude<TabPage, "overview">;
  tab: TabKey;
  file?: string;
  pillar?: string;
}

export type TabRoute = OverviewRoute | PageRoute;

export interface RepoRoute {
  to: "repo";
  project: string;
  page?: RepoPage;
  part?: string;
  doc?: string;
  range?: string;
  trigger?: string;
  area?: string;
  run?: string;
  filter?: string;
  show?: string;
  edge?: string;
  trace?: string;
  open?: string;
  lens?: string;
  pr?: string;
  hide?: string;
  only?: string;
  q?: string;
  full?: string;
}

const MAP_QUERY = ["edge", "trace", "open", "lens", "pr", "hide", "only", "q", "full"] as const;
type MapQuery = Pick<RepoRoute, (typeof MAP_QUERY)[number]>;

export type AppRoute =
  | TabRoute
  | RepoRoute
  | { to: "inbox" }
  | { to: "settings"; section?: string }
  | { to: "welcome" }
  | { to: "home" };

export type Resolve = (routeId: string, params: Record<string, string>) => string;

export interface Query {
  readonly searchParams: { get(name: string): string | null };
}

export interface LocationParts {
  routeId: string | null;
  params: Readonly<Record<string, string | undefined>>;
  url: Query;
}

const TAB_ROUTES: Readonly<Record<TabPage, string>> = {
  overview: "/pr/[tab]/(review)/overview",
  tour: "/pr/[tab]/(review)/tour",
  diff: "/pr/[tab]/(review)/diff",
  log: "/pr/[tab]/log",
  export: "/pr/[tab]/export",
  "agent-output": "/pr/[tab]/agent-output",
};

const REPO_ROUTES: Readonly<Record<RepoPage, string>> = {
  overview: "/repo/[project]/overview",
  architecture: "/repo/[project]/architecture/[[part]]",
  knowledge: "/repo/[project]/knowledge/[[doc]]",
  memory: "/repo/[project]/memory",
  analytics: "/repo/[project]/analytics",
  activity: "/repo/[project]/activity",
  setup: "/repo/[project]/setup",
};

export function isTabRoute(route: AppRoute): route is TabRoute {
  return Object.hasOwn(TAB_ROUTES, route.to);
}

export function isReviewPage(page: string): page is ReviewPageName {
  return page === "overview" || page === "tour" || page === "diff";
}

export function reviewPageAvailable(
  page: ReviewPageName,
  features: { readonly viewTour?: boolean } | null | undefined,
): boolean {
  if (page !== "tour") return true;
  return features?.viewTour ?? true;
}

export function routeShowsBrowser(route: AppRoute | null): boolean {
  return route !== null && route.to !== "settings" && route.to !== "welcome" && route.to !== "home";
}

export function routeIsFullScreen(route: AppRoute | null): boolean {
  return route?.to === "repo" && route.page === "architecture" && route.full === "1";
}

export function replacesEntry(from: AppRoute | null, to: TabRoute): boolean {
  return from !== null && isTabRoute(from) && from.tab === to.tab && from.to === to.to;
}

export function routeIdOf(route: AppRoute): string {
  if (isTabRoute(route)) return TAB_ROUTES[route.to];
  switch (route.to) {
    case "repo":
      return route.page ? REPO_ROUTES[route.page] : "/repo/[project]";
    case "inbox":
      return "/inbox";
    case "settings":
      return "/settings/[[section]]";
    case "welcome":
      return "/welcome";
    default:
      return "/";
  }
}

function encoded(params: Record<string, string | undefined>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [name, value] of Object.entries(params)) {
    if (value !== undefined) out[name] = encodeURIComponent(value);
  }
  return out;
}

function withQuery(path: string, query: Record<string, string | undefined>): string {
  const search = new URLSearchParams();
  for (const [name, value] of Object.entries(query)) if (value !== undefined) search.set(name, value);
  const text = search.toString();
  return text ? `${path}?${text}` : path;
}

export function href(route: AppRoute, resolve: Resolve): string {
  const id = routeIdOf(route);
  if (isTabRoute(route)) {
    const path = resolve(id, { tab: String(route.tab) });
    if (route.to === "overview") return withQuery(path, { section: route.section });
    return withQuery(path, { file: route.file, pillar: route.pillar });
  }
  if (route.to === "repo") {
    const part = route.page === "architecture" ? route.part : undefined;
    const doc = route.page === "knowledge" ? route.doc : undefined;
    const { trigger, area, run } = route.page === "activity" ? route : ({} as Partial<RepoRoute>);
    const filter = route.page === "knowledge" ? route.filter : undefined;
    const show = route.page === "memory" ? route.show : undefined;
    const map: MapQuery = route.page === "architecture" ? mapQuery(route) : {};
    return withQuery(resolve(id, encoded({ project: route.project, part, doc })), { range: route.range, trigger, area, run, filter, show, ...map });
  }
  if (route.to === "settings") return resolve(id, encoded({ section: route.section }));
  return resolve(id, {});
}

function mapQuery(route: MapQuery): MapQuery {
  const out: MapQuery = {};
  for (const name of MAP_QUERY) if (route[name] !== undefined) out[name] = route[name];
  return out;
}

function optional<K extends string>(name: K, value: string | null | undefined): Partial<Record<K, string>> {
  return value === null || value === undefined || value === "" ? {} : ({ [name]: value } as Record<K, string>);
}

function parseTabRoute(to: TabPage, { params, url }: LocationParts): AppRoute | null {
  if (!params.tab || !/^\d+$/.test(params.tab)) return null;
  const tab = Number(params.tab);
  if (to === "overview") return { to, tab, ...optional("section", url.searchParams.get("section")) };
  return {
    to,
    tab,
    ...optional("file", url.searchParams.get("file")),
    ...optional("pillar", url.searchParams.get("pillar")),
  };
}

function activityQuery({ searchParams }: Query): Pick<RepoRoute, "trigger" | "area" | "run"> {
  return {
    ...optional("trigger", searchParams.get("trigger")),
    ...optional("area", searchParams.get("area")),
    ...optional("run", searchParams.get("run")),
  };
}

function mapRouteQuery({ searchParams }: Query): MapQuery {
  return Object.assign({}, ...MAP_QUERY.map((name) => optional(name, searchParams.get(name)))) as MapQuery;
}

function parseRepoRoute(page: RepoPage | undefined, { params, url }: LocationParts): AppRoute | null {
  if (!params.project) return null;
  return {
    to: "repo",
    project: params.project,
    ...(page ? { page } : {}),
    ...optional("part", params.part),
    ...optional("doc", params.doc),
    ...optional("range", url.searchParams.get("range")),
    ...(page === "activity" ? activityQuery(url) : {}),
    ...(page === "architecture" ? mapRouteQuery(url) : {}),
    ...optional("filter", url.searchParams.get("filter")),
    ...optional("show", url.searchParams.get("show")),
  };
}

function keyOf<T extends string>(table: Readonly<Record<T, string>>, id: string): T | undefined {
  return (Object.keys(table) as T[]).find((key) => table[key] === id);
}

export function parseRoute(location: LocationParts): AppRoute | null {
  const id = location.routeId;
  if (id === null) return null;
  const tabPage = keyOf(TAB_ROUTES, id);
  if (tabPage) return parseTabRoute(tabPage, location);
  const repoPage = keyOf(REPO_ROUTES, id);
  if (repoPage || id === "/repo/[project]") return parseRepoRoute(repoPage, location);
  switch (id) {
    case "/":
      return { to: "home" };
    case "/welcome":
      return { to: "welcome" };
    case "/inbox":
      return { to: "inbox" };
    case "/settings/[[section]]":
      return { to: "settings", ...optional("section", location.params.section) };
    default:
      return null;
  }
}
