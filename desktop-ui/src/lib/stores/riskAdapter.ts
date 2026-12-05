import { SvelteMap } from "svelte/reactivity";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { RiskTarget } from "$lib/riskRequests";
import type { RiskFileView, RiskRuleView, RiskTier } from "$lib/pageTypes";
import type { ResourceStore } from "./resourceStore";
import { errorText } from "./settingsAdapter";

export interface RiskView {
  repo: string;
  default: RiskTier;
  rules: RiskRuleView[];
  files: RiskFileView[];
}

export const riskKey = (key: string): ResourceKey => ({ kind: "risk", key });

const targetId = (target: RiskTarget) => `${target.repoRoot}\n${target.remoteRepo ?? ""}`;

interface RiskAdapterDeps {
  store: Pick<ResourceStore, "get" | "show" | "send" | "whenAt">;
}

export class RiskAdapter {
  private readonly shown = new Set<string>();
  private readonly read = new SvelteMap<string, { key: string; version: number }>();

  constructor(private readonly deps: RiskAdapterDeps) {}

  async load(target: RiskTarget, paths: string[]): Promise<RiskView> {
    try {
      return await this.loadResource(target, paths);
    } catch (e) {
      throw errorText(e);
    }
  }

  async loadRules(target: RiskTarget, paths: string[]): Promise<RiskRuleView[]> {
    return (await this.load(target, paths)).rules;
  }

  /**
   * Whether a push moved `target`'s `risk(key)` past the version its last load
   * read, as an importance run's reload does; the Risks tab then loads again.
   * Reactive. Always false before a load.
   */
  pushed(target: RiskTarget): boolean {
    const read = this.read.get(targetId(target));
    if (!read) return false;
    const held = this.deps.store.get(riskKey(read.key));
    return held !== undefined && held.version > read.version;
  }

  private async loadResource(target: RiskTarget, paths: string[]): Promise<RiskView> {
    const ack = await this.deps.store.send({ kind: "load_risk", ...target, paths });
    const key = riskKey(ack.created ?? "");
    // A repo's key stays shown once read, so a later push keeps it fresh.
    if (!this.shown.has(ack.created ?? "")) {
      this.shown.add(ack.created ?? "");
      this.deps.store.show(key);
    }
    const moved = ack.changed.find((c) => c.key.kind === "risk");
    this.read.set(targetId(target), { key: ack.created ?? "", version: moved?.version ?? 0 });
    if (moved) await this.deps.store.whenAt(key, moved.version);
    const held = this.deps.store.get(key)?.value;
    if (held?.kind !== "risk") throw new Error(`no risk rules arrived for ${target.repoRoot}`);
    return held;
  }
}
