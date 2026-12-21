import { app } from "./app.svelte";
import { LogAdapter } from "./logAdapter";
import { showLogWhileOpen } from "./logShown.svelte";
import { resources } from "./resourceStore";
import { tabsResource } from "./tabsResource.svelte";

export const logResource = new LogAdapter({
  store: resources,
  activeKey: () => tabsResource.activeKey,
});

showLogWhileOpen({
  store: resources,
  open: () => app.mainView === "log",
  activeKey: () => tabsResource.activeKey,
});
