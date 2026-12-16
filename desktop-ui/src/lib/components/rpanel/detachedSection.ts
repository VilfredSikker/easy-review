import type { Ai, FlatFinding, ThreadView } from "$lib/pageTypes";
import type { DetachedItem } from "$lib/types";
import { threadDeleteCommand } from "$lib/annotationActions";

export type DetachedTab = "findings" | "comments";

export type DetachedKind = "finding" | "question" | "note" | "comment";

export type DetachedAction =
  | { id: "resolve"; label: "Resolve"; command: "resolve_finding"; args: { findingId: string } }
  | { id: "dismiss"; label: "Dismiss" }
  | { id: "close"; label: "Close"; command: "resolve_thread"; args: { id: string } }
  | { id: "delete"; label: "Delete"; command: "delete_thread" | "delete_github_comment"; args: { id: string } };

export interface DetachedRow {
  kind: DetachedKind;
  id: string;
  file: string;
  originalLine: number | null;
  reason: string;
  title: string;
  finding: FlatFinding | null;
  thread: ThreadView | null;
  actions: DetachedAction[];
}

const TAB_KINDS: Record<DetachedTab, readonly DetachedKind[]> = {
  findings: ["finding"],
  comments: ["question", "note", "comment"],
};

const REASON: Record<string, string> = {
  file_left_diff: "file left the diff",
  line_gone: "line edited or deleted",
  ambiguous: "line repeats",
  hunk_gone: "hunk no longer in the diff",
};

export function detachedReason(item: Pick<DetachedItem, "reason" | "near">): string {
  const label = REASON[item.reason] ?? item.reason.replace(/_/g, " ");
  return item.near == null ? label : `${label}, near line ${item.near}`;
}

function isKind(kind: string): kind is DetachedKind {
  return kind === "finding" || kind === "question" || kind === "note" || kind === "comment";
}

function commentActions(id: string, thread: ThreadView | null): DetachedAction[] {
  const close: DetachedAction = { id: "close", label: "Close", command: "resolve_thread", args: { id } };
  const command = thread ? threadDeleteCommand(thread) : null;
  return command ? [close, { id: "delete", label: "Delete", command, args: { id } }] : [close];
}

export function detachedActions(kind: DetachedKind, id: string, thread: ThreadView | null): DetachedAction[] {
  switch (kind) {
    case "finding":
      return [
        { id: "resolve", label: "Resolve", command: "resolve_finding", args: { findingId: id } },
        { id: "dismiss", label: "Dismiss" },
      ];
    case "question":
    case "note":
      return [
        { id: "close", label: "Close", command: "resolve_thread", args: { id } },
        { id: "delete", label: "Delete", command: "delete_thread", args: { id } },
      ];
    case "comment":
      return commentActions(id, thread);
  }
}

type DetachedSource = Pick<Ai, "detached" | "threads" | "findings">;

export function detachedRows(ai: DetachedSource | null | undefined, tab: DetachedTab): DetachedRow[] {
  const kinds = TAB_KINDS[tab];
  const threads = new Map((ai?.threads ?? []).map((t) => [t.id, t]));
  const findings = new Map((ai?.findings ?? []).map((f) => [f.id, f]));
  const rows: DetachedRow[] = [];
  for (const item of ai?.detached ?? []) {
    if (!isKind(item.kind) || !kinds.includes(item.kind)) continue;
    const thread = item.kind === "finding" ? null : (threads.get(item.id) ?? null);
    rows.push({
      kind: item.kind,
      id: item.id,
      file: item.file,
      originalLine: item.original_line,
      reason: detachedReason(item),
      title: item.title,
      finding: item.kind === "finding" ? (findings.get(item.id) ?? null) : null,
      thread,
      actions: detachedActions(item.kind, item.id, thread),
    });
  }
  return rows;
}

export function detachedCount(ai: DetachedSource | null | undefined, tab: DetachedTab): number {
  const kinds = TAB_KINDS[tab];
  return (ai?.detached ?? []).filter((item) => isKind(item.kind) && kinds.includes(item.kind)).length;
}

export const DETACHED_HEADING = "Could not reattach";

export const CONFIRM_DELETE_MS = 3000;

export function deleteKey(row: Pick<DetachedRow, "kind" | "id">): string {
  return `${row.kind}:${row.id}`;
}

export function pressDelete(armed: string | null, key: string): { armed: string | null; send: boolean } {
  return armed === key ? { armed: null, send: true } : { armed: key, send: false };
}

export function deleteLabel(armed: string | null, key: string): string {
  return armed === key ? "Confirm delete" : "Delete";
}

function rowSubject(row: DetachedRow): string {
  const kind = row.kind === "finding" ? "finding" : row.kind;
  const where = row.originalLine === null ? row.file : `${row.file}:${row.originalLine}`;
  const author = row.thread && row.thread.root.kind !== "you" ? ` by ${row.thread.root.author}` : "";
  const title = row.finding ? ` "${row.finding.title}"` : "";
  return `${kind}${author}${title} on ${where}`;
}

export function actionLabel(row: DetachedRow, verb: string): string {
  return `${verb} ${rowSubject(row)}`;
}

export function detachedTabLabel(count: number): string {
  return count > 0 ? `${count} could not reattach` : "";
}
