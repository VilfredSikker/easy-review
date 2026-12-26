import type { Command } from "$lib/protocol/generated/Command";
import type { ErError } from "$lib/protocol/generated/ErError";
import type { Knowledge } from "$lib/protocol/generated/Knowledge";
import type { KnowledgeEdit } from "$lib/protocol/generated/KnowledgeEdit";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { ResourceStore } from "$lib/stores/resourceStore";

export interface KnowledgeTarget {
  remote: string;
  root: string;
}

export interface KnowledgeBackend {
  readonly resources: Pick<ResourceStore, "read" | "send" | "whenAt">;
}

export function knowledgeKey(remote: string, root: string): ResourceKey {
  return { kind: "knowledge", remote, root };
}

export function errorMessage(error: unknown): string {
  if (error && typeof error === "object" && "message" in error) return String((error as ErError).message);
  return String(error);
}

export class KnowledgeData {
  constructor(
    private readonly backend: KnowledgeBackend,
    private readonly target: () => KnowledgeTarget | null,
  ) {}

  get root(): string {
    return this.target()?.root ?? "";
  }

  get knowledge(): Knowledge | null {
    const target = this.target();
    if (!target) return null;
    const held = this.backend.resources.read(knowledgeKey(target.remote, target.root))?.value;
    return held?.kind === "knowledge" ? held : null;
  }

  edit(edit: KnowledgeEdit): Promise<string | null> {
    return this.run((target) => ({ kind: "knowledge_edit", remote: target.remote, edit }));
  }

  refresh(docIds: string[]): Promise<string | null> {
    return this.run((target) => ({ kind: "refresh_knowledge", remote: target.remote, root: target.root, docIds }));
  }

  private async run(command: (target: KnowledgeTarget) => Command): Promise<string | null> {
    const target = this.target();
    if (!target) return "No project is open";
    const { resources } = this.backend;
    try {
      const ack = await resources.send(command(target));
      await Promise.all(ack.changed.map((changed) => resources.whenAt(changed.key, changed.version)));
      return null;
    } catch (error) {
      return errorMessage(error);
    }
  }
}
