import type { Ai } from "$lib/pageTypes";
import { aiReviewFilter } from "$lib/stores/aiReviewFilter.svelte";

export function useReviewerFilterSync(getAi: () => Ai | null): void {
  $effect(() => {
    const ai = getAi();
    if (!ai) return;
    aiReviewFilter.syncFromFindings(ai.findings, Object.keys(ai.agent_summaries ?? {}));
  });
}
