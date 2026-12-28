import type { Ack } from "$lib/protocol/generated/Ack";
import type { Command } from "$lib/protocol/generated/Command";
import type { MemoryEdit } from "$lib/protocol/generated/MemoryEdit";
import type { MemoryProposalAction } from "$lib/protocol/generated/MemoryProposalAction";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";

export interface MemoryWritesDeps {
  send(command: Command): Promise<Ack>;
  whenAt(key: ResourceKey, version: number): Promise<void>;
}

export function memoryKey(remote: string): ResourceKey {
  return { kind: "memory", remote };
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

export function memoryProposalAction(value: unknown): MemoryProposalAction | null {
  if (typeof value !== "object" || value === null) return null;
  const action = value as Record<string, unknown>;
  const id = typeof action.id === "string" && action.id !== "" ? action.id : null;
  const text = typeof action.text === "string" ? action.text.trim() : null;
  switch (action.kind) {
    case "keep":
      return id !== null ? { kind: "keep", id } : null;
    case "keep_edited":
      return id !== null && text ? { kind: "keep_edited", id, text } : null;
    case "reject":
      return id !== null ? { kind: "reject", id } : null;
    case "keep_all_own":
      return { kind: "keep_all_own" };
    default:
      return null;
  }
}

function remoteOf(args: Record<string, unknown>): string {
  return typeof args.remote === "string" ? args.remote.trim() : "";
}

export function memoryWrites(deps: MemoryWritesDeps) {
  async function sent(command: Command): Promise<void> {
    const ack = await deps.send(command);
    await Promise.all(ack.changed.map(({ key, version }) => deps.whenAt(key, version)));
  }
  function edit(args: Record<string, unknown>): Promise<void> {
    const remote = remoteOf(args);
    const wanted = memoryEdit(args.edit);
    if (remote === "" || wanted === null) return Promise.reject(new Error("A memory edit needs a repository and an entry"));
    return sent({ kind: "edit_memory", remote, edit: wanted });
  }
  function proposal(args: Record<string, unknown>): Promise<void> {
    const remote = remoteOf(args);
    const action = memoryProposalAction(args.action);
    if (remote === "" || action === null) {
      return Promise.reject(new Error("A memory proposal needs a repository and a decision"));
    }
    return sent({ kind: "memory_proposal", remote, action });
  }
  function condense(args: Record<string, unknown>): Promise<void> {
    const remote = remoteOf(args);
    if (remote === "") return Promise.reject(new Error("Learning memory needs a repository"));
    return sent({ kind: "run_memory_condense_for", remote });
  }
  return {
    route(command: string, args: Record<string, unknown> = {}): Promise<void> | null {
      if (command === "edit_memory") return edit(args);
      if (command === "memory_proposal") return proposal(args);
      if (command === "run_memory_condense_for") return condense(args);
      return null;
    },
  };
}
