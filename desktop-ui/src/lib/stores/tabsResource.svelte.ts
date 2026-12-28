import { routePrefetches } from "$lib/prOpen";
import { nameShownTab } from "$lib/tabCommands";
import { app } from "./app.svelte";
import { BrowserViewAdapter } from "./browserView";
import { tabIsStale } from "./diffAdapter";
import { pageView } from "./pageView.svelte";
import { resources } from "./resourceStore";
import { TabsAdapter } from "./tabsAdapter";

export const tabsResource = new TabsAdapter({
  store: resources,
  stale: (row, isActive) => tabIsStale(resources, row, isActive),
});

nameShownTab(() => tabsResource.activeKey);
app.routeCmds((command, args) => tabsResource.route(command, args));
routePrefetches((command, args) => tabsResource.route(command, args) ?? Promise.resolve());

pageView.readTabs(() => (tabsResource.loaded ? { tabs: tabsResource.tabs, active_tab: tabsResource.active } : null));

export const browserView = new BrowserViewAdapter({
  store: resources,
  activeKey: () => tabsResource.activeKey,
});
