import { app } from "./app.svelte";
import { LogAdapter, logKey } from "./logAdapter";
import { resources } from "./resourceStore";
import { tabsResource } from "./tabsResource.svelte";

export const logResource = new LogAdapter({
  store: resources,
  activeKey: () => tabsResource.activeKey,
});

$effect.root(() => {
  $effect(() => {
    if (app.mainView !== "log") return;
    const key = tabsResource.activeKey;
    return key === null ? undefined : resources.show(logKey(key));
  });
});
