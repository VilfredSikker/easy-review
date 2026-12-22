import type { Ack } from "$lib/protocol/generated/Ack";
import type { Command } from "$lib/protocol/generated/Command";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import { memoryEdit } from "$lib/components/overview/overviewMemory";

export interface MemoryWritesDeps {
  send(command: Command): Promise<Ack>;
  whenAt(key: ResourceKey, version: number): Promise<void>;
}

export function memoryKey(remote: string): ResourceKey {
  return { kind: "memory", remote };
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
