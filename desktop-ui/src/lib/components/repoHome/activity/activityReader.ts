import type { Ack } from "$lib/protocol/generated/Ack";
import type { Activity } from "$lib/protocol/generated/Activity";
import type { Command } from "$lib/protocol/generated/Command";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Versioned } from "$lib/protocol/generated/Versioned";

export interface ActivityBackend {
  readonly resources: {
    read(key: ResourceKey): Versioned<Resource> | undefined;
    send(command: Command): Promise<Ack>;
    recheck(keys: readonly ResourceKey[]): void;
  };
}

export interface ActivityData {
  readonly activity: Activity | null;
  showOlder(beforeId: string): Promise<void>;
  undoRun(runId: string): Promise<void>;
  startNewJournal(): Promise<void>;
}

export class ActivityReader implements ActivityData {
  constructor(
    private readonly backend: ActivityBackend,
    private readonly remote: () => string,
  ) {}

  get activity(): Activity | null {
    const remote = this.remote();
    if (!remote) return null;
    const held = this.backend.resources.read({ kind: "activity", remote })?.value;
    return held?.kind === "activity" ? held : null;
  }

  showOlder(beforeId: string): Promise<void> {
    const remote = this.remote();
    return this.send(remote, { kind: "activity_page", remote, beforeId });
  }

  undoRun(runId: string): Promise<void> {
    const remote = this.remote();
    return this.send(remote, { kind: "undo_setup_run", remote, runId });
  }

  startNewJournal(): Promise<void> {
    const remote = this.remote();
    return this.send(remote, { kind: "reset_journal", remote });
  }

  private async send(remote: string, command: Command): Promise<void> {
    await this.backend.resources.send(command);
    this.backend.resources.recheck([{ kind: "activity", remote }]);
  }
}
