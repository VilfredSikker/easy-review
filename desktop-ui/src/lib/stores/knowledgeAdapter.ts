import type { ErError } from "$lib/protocol/generated/ErError";
import type { Knowledge } from "$lib/protocol/generated/Knowledge";
import type { KnowledgeEdit } from "$lib/protocol/generated/KnowledgeEdit";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { ProjectView } from "$lib/pageTypes";
import type { ResourceStore } from "./resourceStore";

export type KnowledgeProject = Pick<ProjectView, "remote" | "root_path" | "remote_only">;

interface KnowledgeAdapterDeps {
  store: Pick<ResourceStore, "get" | "show" | "send" | "whenAt">;
  project: () => KnowledgeProject | null;
  report: (message: string) => void;
}

export function knowledgeKey(remote: string, root: string): ResourceKey {
  return { kind: "knowledge", remote, root };
}

function keyOf(project: KnowledgeProject | null): ResourceKey | null {
  const remote = project?.remote?.trim() ?? "";
  if (!project || remote === "") return null;
  return knowledgeKey(remote, project.remote_only ? "" : project.root_path);
}

function sameKey(a: ResourceKey | null, b: ResourceKey | null): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

function message(e: unknown): string {
  if (e && typeof e === "object" && "message" in e) return String((e as ErError).message);
  return String(e);
}

export class KnowledgeAdapter {
  private shown: { key: ResourceKey; release: () => void } | null = null;

  constructor(private readonly deps: KnowledgeAdapterDeps) {}

  follow(): void {
    const key = keyOf(this.deps.project());
    if (sameKey(this.shown?.key ?? null, key)) return;
    this.shown?.release();
    this.shown = key ? { key, release: this.deps.store.show(key) } : null;
  }

  get knowledge(): Knowledge | null {
    const key = keyOf(this.deps.project());
    if (!key) return null;
    const held = this.deps.store.get(key)?.value;
    return held?.kind === "knowledge" ? held : null;
  }

  async edit(edit: KnowledgeEdit): Promise<boolean> {
    const key = keyOf(this.deps.project());
    if (!key || key.kind !== "knowledge") return false;
    try {
      const ack = await this.deps.store.send({ kind: "knowledge_edit", remote: key.remote, edit });
      await Promise.all(ack.changed.map((changed) => this.deps.store.whenAt(changed.key, changed.version)));
      return true;
    } catch (e) {
      this.deps.report(`Knowledge: ${message(e)}`);
      return false;
    }
  }
}
