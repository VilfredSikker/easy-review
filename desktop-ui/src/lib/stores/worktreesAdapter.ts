import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Worktrees } from "$lib/protocol/generated/Worktrees";
import type { TabSummary, WorktreeRecord } from "$lib/pageTypes";
import type { ResourceStore } from "./resourceStore";

export function worktreesKey(root: string): ResourceKey {
  return { kind: "worktrees", root };
}

/**
 * The rows with `is_current` derived as the snapshot did: the worktree at
 * the root the tab shows (`build_worktrees` compares each path with it).
 */
export function worktreesFromResource(wire: Worktrees, root: string): WorktreeRecord[] {
  return wire.worktrees.map((w) => ({
    path: w.path,
    branch: w.branch,
    is_current: w.path === root,
    is_pr: w.isPr,
    pr_number: w.prNumber,
    is_merged: w.isMerged,
    remote: w.remote,
  }));
}

interface WorktreesAdapterDeps {
  store: Pick<ResourceStore, "get" | "show">;
  activeTab: () => Pick<TabSummary, "repo_root"> | null;
}

export class WorktreesAdapter {
  private shown: { root: string; release: () => void } | null = null;

  constructor(private readonly deps: WorktreesAdapterDeps) {}

  follow(): void {
    const root = this.root();
    if (this.shown?.root === root) return;
    this.shown?.release();
    this.shown = root ? { root, release: this.deps.store.show(worktreesKey(root)) } : null;
  }

  get worktrees(): WorktreeRecord[] {
    const root = this.root();
    if (!root) return [];
    const held = this.deps.store.get(worktreesKey(root))?.value;
    return held?.kind === "worktrees" ? worktreesFromResource(held, root) : [];
  }

  private root(): string {
    return this.deps.activeTab()?.repo_root ?? "";
  }
}
