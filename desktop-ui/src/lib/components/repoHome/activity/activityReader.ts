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
    return this.send({ kind: "activity_page", remote: this.remote(), beforeId });
  }

  undoRun(runId: string): Promise<void> {
    return this.send({ kind: "undo_setup_run", remote: this.remote(), runId });
  }

  startNewJournal(): Promise<void> {
    return this.send({ kind: "reset_journal", remote: this.remote() });
  }

  private async send(command: Command): Promise<void> {
    await this.backend.resources.send(command);
  }
}
