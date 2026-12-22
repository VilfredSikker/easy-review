import type { FlowAcceptanceOrigin } from "$lib/arenaFlowAcceptance";
import { asErError } from "$lib/protocol/client";
import type { PageView } from "$lib/pageTypes";
import type { ArenaRunView } from "$lib/types/arena";

/** Quick and Standard expose seeded verification, which retains its own
 * read-only history path. Only Deep owns explicit flow acceptance. */
export function captureHistoryFlowOrigin(
  snapshot: Pick<PageView, "review_flow" | "review_bucket_er_dir"> | null,
): FlowAcceptanceOrigin | null {
  const flow = snapshot?.review_flow;
  if (flow?.depth !== "deep" || !flow.arena_run_id || !snapshot?.review_bucket_er_dir) return null;
  return { erDir: snapshot.review_bucket_er_dir, runId: flow.arena_run_id };
}

const REFUSED = /review-flow run/i;

// ADR 0141
export async function openArenaHistory(
  runId: string,
  currentFlow: FlowAcceptanceOrigin | null,
  bucketErDir: string | null,
  readers: {
    loadArena: (runId: string) => Promise<ArenaRunView>;
    loadFlow: (origin: FlowAcceptanceOrigin) => Promise<ArenaRunView>;
  },
): Promise<{ snapshot: ArenaRunView; flowOrigin: FlowAcceptanceOrigin | null }> {
  const flowOrigin = currentFlow?.runId === runId ? { ...currentFlow } : null;
  const snapshot = flowOrigin
    ? await readers.loadFlow(flowOrigin)
    : await readers.loadArena(runId);
  if (snapshot.run.id !== runId) throw new Error("Arena history returned a different run");
  if (flowOrigin || !bucketErDir || snapshot.run.config.run_kind !== "review_flow") {
    return { snapshot, flowOrigin };
  }
  const earlier = { erDir: bucketErDir, runId };
  const owned = await readers.loadFlow(earlier).catch((error: unknown) => {
    if (snapshot.run.status !== "complete" || REFUSED.test(asErError(error).message)) return null;
    throw error;
  });
  if (owned?.run.id !== runId) return { snapshot, flowOrigin: null };
  return { snapshot: owned, flowOrigin: earlier };
}
