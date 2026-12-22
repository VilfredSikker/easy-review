import type { ThreadView } from "$lib/pageTypes";
import type { LogStatus } from "$lib/types";
import { visibleCommentThreads, type CommentVisibility } from "$lib/commentVisibility";
import { STATUS_LABEL } from "$lib/logView";
import type { ExportOpts } from "$lib/exportOptions";

/**
 * What the Comments tab lists: GitHub comments under the diff's own hide
 * filters (so the panel never shows a thread the diff is hiding), then every
 * question and note. The tab count, the collapsed rail and the list share it.
 */
export function panelThreads(
  threads: ThreadView[] | null | undefined,
  visibility: CommentVisibility,
  files?: Parameters<typeof visibleCommentThreads>[2],
): ThreadView[] {
  const github = visibleCommentThreads(threads, visibility, files);
  return [...github, ...(threads ?? []).filter((t) => t.kind !== "comment")].filter((t) => !t.detached);
}

export const MAY_HAVE_MOVED = "may have moved";

export type ThreadKind = ThreadView["kind"];
export type KindFilter = "all" | ThreadKind;

export const KIND_FILTERS: readonly { id: KindFilter; label: string }[] = [
  { id: "all", label: "All" },
  { id: "comment", label: "GitHub" },
  { id: "question", label: "Questions" },
  { id: "note", label: "Notes" },
];

export const KIND_LABEL: Record<ThreadKind, string> = {
  comment: "Comment",
  question: "Question",
  note: "Note",
};

export type KindCounts = Record<KindFilter, number>;

export function kindCounts(threads: readonly ThreadView[]): KindCounts {
  const counts: KindCounts = { all: threads.length, comment: 0, question: 0, note: 0 };
  for (const t of threads) counts[t.kind]++;
  return counts;
}

/**
 * Unresolved first, then in the diff's file order, then by line — the order a
 * reader meets them scrolling the diff. A file the diff does not list (a filter
 * hid it) sorts after every listed one rather than jumping to the top.
 */
export function commentRows(
  threads: readonly ThreadView[],
  kind: KindFilter,
  fileOrder: readonly string[],
): ThreadView[] {
  const rank = new Map(fileOrder.map((path, i) => [path, i]));
  const fileRank = (path: string) => rank.get(path) ?? fileOrder.length;
  return threads
    .filter((t) => kind === "all" || t.kind === kind)
    .sort(
      (a, b) =>
        Number(a.resolved) - Number(b.resolved) ||
        fileRank(a.file) - fileRank(b.file) ||
        a.file.localeCompare(b.file) ||
        a.line - b.line,
    );
}

export type ThreadStatus = Extract<LogStatus, "open" | "changed_since" | "resolved">;
export type StatusFilter = "all" | ThreadStatus;

export function threadStatus(thread: Pick<ThreadView, "resolved" | "changed_since">): ThreadStatus {
  if (thread.resolved) return "resolved";
  return thread.changed_since ? "changed_since" : "open";
}

export const STATUS_FILTERS: readonly { id: StatusFilter; label: string }[] = [
  { id: "all", label: "Any" },
  { id: "open", label: STATUS_LABEL.open },
  { id: "changed_since", label: STATUS_LABEL.changed_since },
  { id: "resolved", label: STATUS_LABEL.resolved },
];

export const STATUS_EMPTY: Record<ThreadStatus, string> = {
  open: "No open threads.",
  changed_since: "No thread has changed since it was written.",
  resolved: "No resolved threads.",
};

export type StatusCounts = Record<StatusFilter, number>;

export function statusCounts(threads: readonly Pick<ThreadView, "resolved" | "changed_since">[]): StatusCounts {
  const counts: StatusCounts = { all: threads.length, open: 0, changed_since: 0, resolved: 0 };
  for (const t of threads) counts[threadStatus(t)]++;
  return counts;
}

export function byStatus<T extends Pick<ThreadView, "resolved" | "changed_since">>(
  threads: readonly T[],
  status: StatusFilter,
): T[] {
  return status === "all" ? [...threads] : threads.filter((t) => threadStatus(t) === status);
}

export function byKind<T extends Pick<ThreadView, "kind">>(threads: readonly T[], kind: KindFilter): T[] {
  return kind === "all" ? [...threads] : threads.filter((t) => t.kind === kind);
}

export function quickCopyOpts(
  kind: KindFilter,
  status: StatusFilter,
  rows: readonly Pick<ThreadView, "id" | "kind">[],
): ExportOpts {
  const opts: ExportOpts = {
    includeComments: kind === "all" || kind === "comment",
    includeQuestions: kind === "all" || kind === "question",
    includeNotes: kind === "all" || kind === "note",
    includeFindings: false,
    includeAnnotations: kind === "all" && status === "all",
    includeChecklist: false,
    onlyUnresolved: false,
  };
  if (status === "all") return opts;
  const ids = (k: ThreadKind) => rows.filter((t) => t.kind === k).map((t) => t.id);
  return {
    ...opts,
    includeCommentIds: ids("comment"),
    includeQuestionIds: ids("question"),
    includeNoteIds: ids("note"),
  };
}

export function lineRange(line: number, lineEnd?: number | null): string {
  return lineEnd != null && lineEnd !== line ? `${line}–${lineEnd}` : String(line);
}

export interface ReplyTally {
  replies: number;
  ai: number;
}

export function replyTally(thread: Pick<ThreadView, "replies">): ReplyTally {
  return { replies: thread.replies.length, ai: thread.replies.filter((r) => r.kind === "ai").length };
}

/** Comments go to GitHub; questions and notes never leave the machine. */
export function threadAudience(kind: ThreadKind): string {
  return kind === "comment" ? "GitHub" : "only you";
}

export function threadExcerpt(body: string, max = 110): string {
  const flat = body.replace(/\s+/g, " ").trim();
  return flat.length > max ? `${flat.slice(0, max - 2)}…` : flat;
}

const NOTES_SUBTAB_KEY = "notesPanelSubTab";
export const COMMENTS_KIND_KEY = "er.rightPanel.commentsKind";

/** Reads the kind filter, carrying over the old Notes tab's sub-filter once. */
export function loadKindFilter(storage: Pick<Storage, "getItem" | "setItem" | "removeItem">): KindFilter {
  const current = storage.getItem(COMMENTS_KIND_KEY);
  if (current === "all" || current === "comment" || current === "question" || current === "note") {
    return current;
  }
  const legacy = storage.getItem(NOTES_SUBTAB_KEY);
  const LEGACY: Record<string, KindFilter> = { notes: "note", questions: "question" };
  const migrated: KindFilter = (legacy && LEGACY[legacy]) || "all";
  storage.setItem(COMMENTS_KIND_KEY, migrated);
  storage.removeItem(NOTES_SUBTAB_KEY);
  return migrated;
}
