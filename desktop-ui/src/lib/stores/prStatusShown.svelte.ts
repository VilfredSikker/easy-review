import type { PageView } from "$lib/pageTypes";
import { prStatusKey, type PrAdapter } from "./prAdapter";
import type { ResourceStore } from "./resourceStore";

export function showPrStatus(
  view: () => PageView | null,
  adapter: Pick<PrAdapter, "target">,
  store: Pick<ResourceStore, "show">,
): () => void {
  return $effect.root(() => {
    const branch = $derived.by(() => {
      const current = view();
      return current?.local_branch ?? current?.branch;
    });
    const target = $derived(adapter.target(branch));
    const remote = $derived(target?.remote ?? null);
    const number = $derived(target?.number ?? null);
    $effect(() => {
      if (remote === null || number === null) return;
      return store.show(prStatusKey({ remote, number }));
    });
  });
}
