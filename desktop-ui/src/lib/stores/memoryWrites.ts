import type { Ack } from "$lib/protocol/generated/Ack";
import type { Command } from "$lib/protocol/generated/Command";
import type { MemoryEdit } from "$lib/protocol/generated/MemoryEdit";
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

export function memoryWrites(deps: MemoryWritesDeps) {
  async function edit(args: Record<string, unknown>): Promise<void> {
    const remote = typeof args.remote === "string" ? args.remote.trim() : "";
    const wanted = memoryEdit(args.edit);
    if (remote === "" || wanted === null) throw new Error("A memory edit needs a repository and an entry");
    const ack = await deps.send({ kind: "edit_memory", remote, edit: wanted });
    await Promise.all(ack.changed.map(({ key, version }) => deps.whenAt(key, version)));
  }
  return {
    route(command: string, args: Record<string, unknown> = {}): Promise<void> | null {
      if (command === "edit_memory") return edit(args);
      return null;
    },
  };
}
