import type { ThreadMessage, ThreadView } from "./pageTypes";

export type PrimaryAction = "askAi" | "elaborate" | "reply" | "copyAsPrompt" | "resolve" | "promote" | "delete";
export type OverflowAction = "copy" | "copyAsPrompt" | "promoteNote" | "resolve" | "edit" | "validate" | "delete";

export interface OverflowItem {
  id: string;
  label: string;
  title?: string;
  disabled?: boolean;
  danger?: boolean;
  onselect: () => void;
}

export interface ThreadActionInput {
  kind: ThreadView["kind"];
  resolved: boolean;
  promoted: boolean;
  documentAnchored: boolean;
  rootEditable: boolean;
  deletable?: boolean;
}

export type DeleteCommand = "delete_thread" | "delete_github_comment";

type DeleteTarget = Pick<ThreadView, "kind" | "github_id">;

export function threadDeleteCommand(thread: DeleteTarget & { root: Pick<ThreadMessage, "kind"> }): DeleteCommand | null {
  return messageDeleteCommand(thread, thread.root);
}

export function messageDeleteCommand(thread: DeleteTarget, message: Pick<ThreadMessage, "kind">): DeleteCommand | null {
  if (thread.kind !== "comment" || thread.github_id == null || message.kind === "ai") return "delete_thread";
  return message.kind === "you" ? "delete_github_comment" : null;
}

export interface ThreadActions {
  primary: PrimaryAction[];
  overflow: OverflowAction[];
}

const KIND_STYLE: Record<ThreadView["kind"], { label: string; color: string }> = {
  comment: { label: "Comment", color: "var(--color-comment)" },
  question: { label: "Question", color: "var(--color-question)" },
  note: { label: "Note", color: "var(--color-note)" },
};

export const kindStyle = (kind: ThreadView["kind"]) => KIND_STYLE[kind];

export function lineRangeLabel(line: number, lineEnd?: number | null): string | null {
  if (line <= 0) return null;
  return lineEnd && lineEnd > line ? `L${line}–${lineEnd}` : `L${line}`;
}

export function authorLabel(kind: "you" | "human" | "ai", author: string): string {
  if (kind === "you") return "You";
  return kind === "ai" ? "Claude" : author;
}

export function threadActions(t: ThreadActionInput): ThreadActions {
  return { primary: primaryActions(t), overflow: overflowActions(t) };
}

function primaryActions(t: ThreadActionInput): PrimaryAction[] {
  if (t.resolved) return ["reply"];
  if (t.kind === "comment") return ["reply", "resolve"];
  const promote: PrimaryAction[] = t.promoted || t.documentAnchored ? [] : ["promote"];
  const handoff: PrimaryAction[] = promptOnCard(t) ? ["copyAsPrompt"] : [];
  return ["askAi", "elaborate", "reply", ...handoff, ...promote, "delete"];
}

function promptOnCard(t: ThreadActionInput): boolean {
  return t.kind === "note" && !t.resolved;
}

function overflowActions(t: ThreadActionInput): OverflowAction[] {
  const isLocal = t.kind !== "comment";
  const open = !t.resolved;
  const overflow: OverflowAction[] = promptOnCard(t) ? ["copy"] : ["copy", "copyAsPrompt"];
  if (t.kind === "question" && open) overflow.push("promoteNote");
  if (isLocal && open) overflow.push("resolve");
  if (t.rootEditable) overflow.push("edit");
  if (t.kind !== "question") overflow.push("validate");
  if ((!isLocal || !open) && t.deletable !== false) overflow.push("delete");
  return overflow;
}

export const FIX_FINDINGS_COMMAND = "fix-findings";

export function elaborateTitle(kind: ThreadView["kind"]): string {
  return kind === "note"
    ? "Rewrite this note into a self-contained instruction an agent can act on (local reply, does not answer)"
    : "Rewrite this question so it stands on its own, naming the code it is about (local reply, does not answer)";
}

export function askAiTitle(kind: ThreadView["kind"]): string {
  return kind === "note"
    ? "Ask AI whether this change is right and what it touches (local reply, not posted to GitHub)"
    : "Ask AI to answer this question from the code (local reply, not posted to GitHub)";
}
