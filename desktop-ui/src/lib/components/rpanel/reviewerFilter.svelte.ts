import type { AiSnapshot } from "$lib/types";
import { aiReviewFilter } from "$lib/stores/aiReviewFilter.svelte";

export function useReviewerFilterSync(getAi: () => AiSnapshot | null): void {
  $effect(() => {
    const ai = getAi();
    if (!ai) return;
    aiReviewFilter.syncFromFindings(ai.findings, Object.keys(ai.agent_summaries ?? {}));
  });
}
