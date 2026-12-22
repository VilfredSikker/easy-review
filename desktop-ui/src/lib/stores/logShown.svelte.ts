import type { TabKey } from "$lib/protocol/generated/TabKey";
import { logKey } from "./logAdapter";
import type { ResourceStore } from "./resourceStore";

export interface LogShownDeps {
  store: Pick<ResourceStore, "show">;
  open: () => boolean;
  activeKey: () => TabKey | null;
}

export function showLogWhileOpen(deps: LogShownDeps): () => void {
  return $effect.root(() => {
    $effect(() => {
      if (!deps.open()) return;
      const key = deps.activeKey();
      return key === null ? undefined : deps.store.show(logKey(key));
    });
  });
}
