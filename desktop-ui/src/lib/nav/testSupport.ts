import type { Tabs } from "$lib/protocol/generated/Tabs";
import { createNavigator } from "./navigator";
import { routeIdOf, type AppRoute, type Resolve } from "./routes";

const resolveRoute: Resolve = (id, params) =>
  id
    .replace(/\/\([^)]*\)/g, "")
    .replace(/\/\[\[(\w+)\]\]/g, (_, name: string) => (params[name] ? `/${params[name]}` : ""))
    .replace(/\[(\w+)\]/g, (_, name: string) => params[name]);

export function fakeHistory(tabs?: () => Tabs | null, features?: () => { viewTour?: boolean } | null) {
  const callbacks: (() => void)[] = [];
  const gone: { url: string; replace: boolean }[] = [];
  const page = {
    route: { id: "/" as string | null },
    params: {} as Record<string, string | undefined>,
    url: new URL("http://app.test/"),
  };
  const targets = new Map<string, AppRoute>();
  const nav = createNavigator({
    page,
    resolve: resolveRoute,
    goto: async (url, options) => {
      gone.push({ url, replace: options?.replace ?? false });
      const route = targets.get(url);
      if (route) show(route);
    },
    preloadCode: async (url) => {
      gone.push({ url: `preload ${url}`, replace: false });
    },
    afterNavigate: (callback) => callbacks.push(callback),
    tabs,
    features,
  });

  function show(route: AppRoute) {
    const url = new URL(nav.href(route), "http://app.test");
    targets.set(nav.href(route), route);
    const params: Record<string, string | undefined> = {};
    if ("tab" in route) params.tab = String(route.tab);
    if (route.to === "repo") Object.assign(params, { project: route.project, part: route.part, doc: route.doc });
    if (route.to === "settings") params.section = route.section;
    page.route.id = routeIdOf(route);
    page.params = params;
    page.url = url;
    for (const callback of callbacks) callback();
  }

  function expecting(...routes: AppRoute[]) {
    for (const route of routes) targets.set(nav.href(route), route);
  }

  return { nav, page, gone, show, expecting };
}
