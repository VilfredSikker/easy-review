import type { Memory } from "$lib/protocol/generated/Memory";
import type { MemoryEdit } from "$lib/protocol/generated/MemoryEdit";
import type { MemoryRow } from "$lib/protocol/generated/MemoryRow";
import type { PillTone } from "$lib/pillTone";

export interface MemoryEntryView {
  id: string;
  text: string;
  enabled: boolean;
  source: string;
  sourceTitle: string;
  state: { label: string; tone: PillTone } | null;
}

export interface MemoryView {
  repo: string;
  entries: MemoryEntryView[];
  notSent: number;
}

const SOURCES: Record<MemoryRow["source"], { label: string; title: string }> = {
  user: { label: "You", title: "Written by a person" },
  agent: { label: "Agent", title: "Proposed by an agent; off until you turn it on" },
  setup: { label: "Setup", title: "Taken from the repo's instruction files by repo setup" },
  learned: { label: "Learned", title: "Condensed from repeated dismissals; off until you turn it on" },
  other: { label: "Other", title: "Written by a newer er; kept as it is" },
};

function source(row: MemoryRow): { label: string; title: string } {
  if (row.edited && row.source !== "user") {
    return { label: "Edited", title: `${SOURCES[row.source].title}, then edited by a person` };
  }
  return SOURCES[row.source];
}

function state(row: MemoryRow): MemoryEntryView["state"] {
  if (!row.enabled) return { label: "Off", tone: "neutral" };
  if (!row.sent) return { label: "Over the cap", tone: "warning" };
  return null;
}

export function memoryView(data: Memory | null): MemoryView | null {
  if (data === null) return null;
  return {
    repo: data.repo,
    notSent: data.notSent,
    entries: data.entries.map((row) => {
      const from = source(row);
      return {
        id: row.id,
        text: row.text,
        enabled: row.enabled,
        source: from.label,
        sourceTitle: from.title,
        state: state(row),
      };
    }),
  };
}

export function memoryEdit(value: unknown): MemoryEdit | null {
  if (typeof value !== "object" || value === null) return null;
  const edit = value as Record<string, unknown>;
  const id = typeof edit.id === "string" ? edit.id : null;
  const text = typeof edit.text === "string" ? edit.text.trim() : null;
  switch (edit.kind) {
    case "add":
      return text ? { kind: "add", text } : null;
    case "edit":
      return id !== null && text ? { kind: "edit", id, text } : null;
    case "set_enabled":
      return id !== null && typeof edit.enabled === "boolean" ? { kind: "set_enabled", id, enabled: edit.enabled } : null;
    case "delete":
      return id !== null ? { kind: "delete", id } : null;
    default:
      return null;
  }
}
