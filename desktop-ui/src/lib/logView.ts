import type { Log, LogCommit, LogEntry, LogEvent, LogItem, LogItemKind, LogStatus } from "$lib/types";

export type LogItemEntry = { entry: "item" } & LogItem;
export type LogCommitEntry = { entry: "commit" } & LogCommit;

export const LOG_STATUSES: readonly LogStatus[] = ["open", "changed_since", "resolved", "dismissed", "detached"];

export const STATUS_LABEL: Record<LogStatus, string> = {
  open: "open",
  changed_since: "changed since",
  resolved: "resolved",
  dismissed: "dismissed",
  detached: "detached",
};

export const ITEM_KIND_LABEL: Record<LogItemKind, string> = {
  comment: "Comment",
  question: "Question",
  note: "Note",
  finding: "Finding",
};

export const NO_SAVED_CODE = "no saved code";

export function isClosed(status: LogStatus): boolean {
  return status === "resolved" || status === "dismissed";
}

export function isItem(entry: LogEntry): entry is LogItemEntry {
  return entry.entry === "item";
}

export function entryKey(entry: LogEntry): string {
  return isItem(entry) ? `item:${entry.id}` : `commit:${entry.sha}`;
}

export function logItems(log: Log | null): LogItemEntry[] {
  return (log?.entries ?? []).filter(isItem);
}

export type LogStatusCounts = Record<LogStatus, number>;

export function logStatusCounts(items: readonly Pick<LogItem, "status">[]): LogStatusCounts {
  const counts: LogStatusCounts = { open: 0, changed_since: 0, resolved: 0, dismissed: 0, detached: 0 };
  for (const item of items) counts[item.status]++;
  return counts;
}

export function statusSummary(counts: LogStatusCounts): string {
  return LOG_STATUSES.filter((status) => counts[status] > 0)
    .map((status) => `${counts[status]} ${STATUS_LABEL[status]}`)
    .join(" · ");
}

export function selectedItem(items: readonly LogItemEntry[], id: string | null): LogItemEntry | null {
  return items.find((item) => item.id === id) ?? items[0] ?? null;
}

export function stepSelection(items: readonly LogItemEntry[], id: string | null, delta: number): string | null {
  if (items.length === 0) return null;
  const at = items.findIndex((item) => item.id === id);
  const from = at === -1 ? 0 : at;
  const next = Math.min(items.length - 1, Math.max(0, from + delta));
  return items[next].id;
}

export function itemLocation(item: Pick<LogItem, "file" | "line" | "line_end">): string {
  if (item.line === null) return item.file;
  const end = item.line_end !== null && item.line_end !== item.line ? `–${item.line_end}` : "";
  return `${item.file}:${item.line}${end}`;
}

export function itemHeadline(item: Pick<LogItem, "title" | "body_markdown">, max = 120): string {
  const flat = (item.title || item.body_markdown).replace(/\s+/g, " ").trim();
  return flat.length > max ? `${flat.slice(0, max - 1)}…` : flat;
}

export function dispositionLabel(disposition: string | null): string {
  return disposition ? disposition.replace(/_/g, " ") : "";
}

export function eventLabel(event: Pick<LogEvent, "kind" | "author" | "disposition" | "commit">): string {
  const disposition = dispositionLabel(event.disposition);
  switch (event.kind) {
    case "reply":
      return `${event.author || "You"} replied`;
    case "lines_changed":
      return "its lines changed since";
    case "resolved":
      return disposition ? `resolved · ${disposition}` : "resolved";
    case "dismissed":
      return disposition ? `dismissed · ${disposition}` : "dismissed";
    case "linked_commit":
      return `commit ${shortSha(event.commit)}`;
  }
}

export function shortSha(sha: string | null): string {
  return sha ? sha.slice(0, 7) : "";
}

export function commitSubject(log: Log | null, sha: string | null): string {
  if (!sha) return "";
  const listed = (log?.entries ?? []).find(
    (entry): entry is LogCommitEntry => entry.entry === "commit" && entry.sha.toLowerCase() === sha.toLowerCase(),
  );
  return listed?.subject ?? "";
}

export function linkedItemLabel(items: readonly Pick<LogItem, "id" | "kind">[], id: string): string {
  const linked = items.find((item) => item.id === id);
  return `→ ${linked ? ITEM_KIND_LABEL[linked.kind] : id}`;
}

export type LogKeyAction = "back" | "next" | "prev";

export type LogKeyEvent = Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey" | "defaultPrevented">;

export type LogKeyTarget = { tagName: string; isContentEditable: boolean } | null;

export function logKeyAction(e: LogKeyEvent, target: LogKeyTarget, blocked: boolean): LogKeyAction | null {
  if (blocked || e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return null;
  if (target && (["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName) || target.isContentEditable)) return null;
  if (e.key === "Escape") return "back";
  if (e.key === "j" || e.key === "ArrowDown") return "next";
  if (e.key === "k" || e.key === "ArrowUp") return "prev";
  return null;
}
