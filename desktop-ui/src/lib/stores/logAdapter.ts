import type { Log } from "$lib/protocol/generated/Log";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { ResourceStore } from "./resourceStore";

export function logKey(tab: TabKey): ResourceKey {
  return { kind: "log", tab };
}

interface LogAdapterDeps {
  store: Pick<ResourceStore, "read">;
  activeKey: () => TabKey | null;
}

export class LogAdapter {
  constructor(private readonly deps: LogAdapterDeps) {}

  private held(): { version: number; log: Log } | null {
    const key = this.deps.activeKey();
    if (key === null) return null;
    const held = this.deps.store.read(logKey(key));
    if (held?.value.kind !== "log") return null;
    return { version: held.version, log: held.value };
  }

  get log(): Log | null {
    const held = this.held();
    return held && held.version > 0 ? held.log : null;
  }

  get loading(): boolean {
    return this.deps.activeKey() !== null && this.log === null;
  }
}
