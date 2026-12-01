import type { ThreadSnapshot } from "./types";

export type PrimaryAction = "askAi" | "elaborate" | "reply" | "sendToAgent" | "resolve" | "promote" | "delete";
export type OverflowAction = "copy" | "push" | "promoteNote" | "resolve" | "edit" | "validate" | "delete";

export interface OverflowItem {
  id: string;
  label: string;
  title?: string;
  disabled?: boolean;
  danger?: boolean;
  onselect: () => void;
}

export interface ThreadActionInput {
  kind: ThreadSnapshot["kind"];
  synced: boolean;
  resolved: boolean;
  promoted: boolean;
  documentAnchored: boolean;
  rootEditable: boolean;
}

export interface ThreadActions {
  primary: PrimaryAction[];
  overflow: OverflowAction[];
}

const KIND_STYLE: Record<ThreadSnapshot["kind"], { label: string; color: string }> = {
  comment: { label: "Comment", color: "var(--color-comment)" },
  question: { label: "Question", color: "var(--color-question)" },
  note: { label: "Note", color: "var(--color-note)" },
};

export const kindStyle = (kind: ThreadSnapshot["kind"]) => KIND_STYLE[kind];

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
  const agent: PrimaryAction[] = t.kind === "note" ? ["sendToAgent"] : [];
  return ["askAi", "elaborate", "reply", ...agent, ...promote, "delete"];
}

function overflowActions(t: ThreadActionInput): OverflowAction[] {
  const isLocal = t.kind !== "comment";
  const open = !t.resolved;
  const overflow: OverflowAction[] = ["copy"];
  if (!isLocal && !t.synced) overflow.push("push");
  if (t.kind === "question" && open) overflow.push("promoteNote");
  if (isLocal && open) overflow.push("resolve");
  if (t.rootEditable) overflow.push("edit");
  if (t.kind !== "question") overflow.push("validate");
  if (!isLocal || !open) overflow.push("delete");
  return overflow;
}

export const SEND_TO_AGENT_COMMAND = "send-to-agent";

export interface AgentButton {
  label: string;
  title: string;
  disabled: boolean;
}

export function sendToAgentButton(o: { remotePr: boolean; running: boolean }): AgentButton {
  if (o.remotePr) {
    return {
      label: "Send to agent",
      title: "Off on a remote PR tab: the agent edits a working tree. Check the PR out locally to use it.",
      disabled: true,
    };
  }
  if (o.running) {
    return { label: "Agent working…", title: "An agent is already carrying out a note in this tab", disabled: true };
  }
  return {
    label: "Send to agent",
    title: "Hand this note to your agent CLI to carry out in the working tree (takes an agent slot)",
    disabled: false,
  };
}

export function elaborateTitle(kind: ThreadSnapshot["kind"]): string {
  return kind === "note"
    ? "Rewrite this note into a self-contained instruction an agent can act on (local reply, does not answer)"
    : "Rewrite this question so it stands on its own, naming the code it is about (local reply, does not answer)";
}

export function askAiTitle(kind: ThreadSnapshot["kind"]): string {
  return kind === "note"
    ? "Ask AI whether this change is right and what it touches (local reply, not posted to GitHub)"
    : "Ask AI to answer this question from the code (local reply, not posted to GitHub)";
}
