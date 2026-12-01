import { app } from "$lib/stores/app.svelte";
import { commentAutoPullKey } from "$lib/prUrl";

// eslint-disable-next-line svelte/prefer-svelte-reactivity -- once-per-PR cache, never read reactively
const pulledKeys = new Set<string>();
const MAX_KEYS = 128;

function remember(key: string) {
  pulledKeys.add(key);
  if (pulledKeys.size > MAX_KEYS) {
    const oldest = pulledKeys.values().next().value;
    if (oldest) pulledKeys.delete(oldest);
  }
}

export function useCommentAutoPull(): void {
  let inFlight = $state<string | null>(null);

  $effect(() => {
    if (app.pendingTabSwitch) return;
    const key = commentAutoPullKey(app.snapshot);
    if (!key || inFlight === key || pulledKeys.has(key)) return;
    inFlight = key;
    void (async () => {
      await app.cmd("pull_github_comments");
      if (!app.pendingTabSwitch && commentAutoPullKey(app.snapshot) === key) remember(key);
      if (inFlight === key) inFlight = null;
    })();
  });
}
