import { agentCatalogEntry } from "$lib/arena/agents";
import type { ArenaRunSnapshot } from "$lib/types/arena";
import type { ArenaStartConfig } from "$lib/stores/arena.svelte";

export function isArenaRunFromConfig(config: ArenaStartConfig | null): boolean {
  if (!config) return false;
  if (config.mode === "agents" && config.agent_groups?.length) {
    return config.agent_groups.some((g) => g.models.length >= 2);
  }
  return (config.reviewers?.length ?? 0) >= 2;
}

export function isArenaRunFromSnapshot(snap: ArenaRunSnapshot): boolean {
  return snap.run.config.run_kind === "review_flow" || isSeededRunFromSnapshot(snap) || snap.run.reviewers.length >= 2;
}

export function isSeededRunFromSnapshot(snap: ArenaRunSnapshot): boolean {
  return snap.run.config.run_kind === "seeded";
}

export function seededVerificationNotice(snap: ArenaRunSnapshot): string {
  if (snap.run.status === "complete") {
    return "Verification complete. Results apply automatically to the matching review.";
  }
  if (snap.run.status === "failed") return "Verification failed. Check the run errors.";
  if (snap.run.status === "cancelled") return "Verification cancelled.";
  return "Verification is running. Results appear in Review when it completes.";
}

export function isSingleReviewRun(
  config: ArenaStartConfig | null,
  snap: ArenaRunSnapshot | null,
): boolean {
  if (snap) {
    if (snap.run.config.run_kind === "review_flow" || isSeededRunFromSnapshot(snap)) return false;
    return snap.run.reviewers.length === 1;
  }
  if (!config) return false;
  if (config.mode === "agents" && config.agent_groups?.length) {
    return config.agent_groups.every((g) => g.models.length === 1);
  }
  return (config.reviewers?.length ?? 0) === 1;
}

export function agentLabelFromSnapshot(snap: ArenaRunSnapshot): string {
  const kind = snap.run.config.agent_kind;
  if (kind) {
    return agentCatalogEntry(kind, kind, "").label;
  }
  const name = snap.run.reviewers[0]?.name;
  return name ?? "General";
}
