import type { ThreadSnapshot } from "./types";

export interface CommentVisibility {
  hideAll: boolean;
  hideResolved: boolean;
  hideOutdated: boolean;
  hideComments: boolean;
  hideFindings: boolean;
  hideQuestions: boolean;
  hideNotes: boolean;
}

export const DEFAULT_COMMENT_VISIBILITY: CommentVisibility = {
  hideAll: false,
  hideResolved: true,
  hideOutdated: true,
  hideComments: false,
  hideFindings: false,
  hideQuestions: false,
  hideNotes: false,
};

export const ALL_VISIBLE: CommentVisibility = {
  hideAll: false,
  hideResolved: false,
  hideOutdated: false,
  hideComments: false,
  hideFindings: false,
  hideQuestions: false,
  hideNotes: false,
};

export function commentThreads(threads: ThreadSnapshot[] | undefined | null): ThreadSnapshot[] {
  return threads?.filter((t) => t.kind === "comment") ?? [];
}

type DiffFiles = { hunks: { threads: ThreadSnapshot[] }[] }[] | null | undefined;

export function commentThreadsFromDiff(
  aiThreads: ThreadSnapshot[] | undefined | null,
  files?: DiffFiles,
): ThreadSnapshot[] {
  const hunkById = new Map<string, ThreadSnapshot>();
  for (const file of files ?? []) {
    for (const hunk of file.hunks ?? []) {
      for (const t of hunk.threads ?? []) {
        if (t.kind === "comment") hunkById.set(t.id, t);
      }
    }
  }
  const seen = new Set<string>();
  const out: ThreadSnapshot[] = [];
  for (const t of commentThreads(aiThreads)) {
    seen.add(t.id);
    out.push(hunkById.get(t.id) ?? t);
  }
  for (const [id, t] of hunkById) {
    if (!seen.has(id)) out.push(t);
  }
  return out;
}

export function unpushedLocalCommentThreads(
  threads: ThreadSnapshot[] | undefined | null,
  files?: DiffFiles,
): ThreadSnapshot[] {
  return commentThreadsFromDiff(threads, files).filter(
    (t) => t.source === "local" && !t.synced,
  );
}

export function visibleCommentThreads(
  threads: ThreadSnapshot[] | undefined | null,
  visibility: CommentVisibility,
  files?: DiffFiles,
): ThreadSnapshot[] {
  const all = commentThreadsFromDiff(threads, files);
  if (visibility.hideAll) return [];
  return all.filter(
    (thread) =>
      !(visibility.hideResolved && thread.resolved) &&
      !(visibility.hideOutdated && thread.stale),
  );
}

export function toggleCommentFilter(
  current: CommentVisibility,
  key: "hideOutdated" | "hideResolved" | "hideAll",
): CommentVisibility {
  if (key === "hideAll") {
    return { ...current, hideAll: !current.hideAll };
  }
  return { ...current, [key]: !current[key], hideAll: false };
}

export function hiddenCommentsHint(hiddenCount: number, visibility: CommentVisibility): string {
  const n = `${hiddenCount} comment${hiddenCount === 1 ? "" : "s"} hidden`;
  if (visibility.hideAll) {
    return `${n}. Turn off Hide all above to show them.`;
  }
  return `${n} (resolved/outdated). Turn off Hide resolved or Hide outdated above to show them.`;
}

type KindKey =
  | "hideComments"
  | "hideFindings"
  | "hideQuestions"
  | "hideNotes"
  | "hideResolved"
  | "hideOutdated";

export function kindShown(vis: CommentVisibility, key: KindKey): boolean {
  return !vis.hideAll && !vis[key];
}

export function toggleKindShown(vis: CommentVisibility, key: KindKey): Partial<CommentVisibility> {
  if (vis.hideAll) return { hideAll: false, [key]: false };
  return { [key]: !vis[key] };
}

export function commentFilterCounts(
  threads: ThreadSnapshot[] | undefined | null,
  files?: DiffFiles,
): { resolved: number; outdated: number } {
  const all = commentThreadsFromDiff(threads, files);
  return {
    resolved: all.filter((t) => t.resolved).length,
    outdated: all.filter((t) => t.stale).length,
  };
}

export function hiddenGithubHint(hidden: number, vis: CommentVisibility): string {
  const n = `${hidden} GitHub comment${hidden === 1 ? "" : "s"} hidden`;
  if (vis.hideAll) return `${n}: all annotations are hidden. Tick Comments in the display menu to show them.`;
  return `${n} (resolved or outdated). Show them from the display menu.`;
}
