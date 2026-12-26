import type { Ack } from "$lib/protocol/generated/Ack";
import type { ArchCompare } from "$lib/protocol/generated/ArchCompare";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
import type { Command } from "$lib/protocol/generated/Command";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { errorText } from "$lib/stores/settingsAdapter";

export interface ArchBackend {
  readonly resources: {
    read(key: ResourceKey): Versioned<Resource> | undefined;
    send(command: Command): Promise<Ack>;
  };
}

export interface ArchWhere {
  remote: string | null;
  root: string;
}

export class ArchView {
  pr = $state<number | null>(null);
  docs = $state(false);
  compareOn = $state(false);
  comparedAt = $state<string | null>(null);
  failure = $state<string | null>(null);

  constructor(
    private readonly backend: ArchBackend,
    private readonly where: () => ArchWhere,
  ) {}

  get ready(): boolean {
    const { remote, root } = this.where();
    return remote !== null && remote !== "" && root !== "";
  }

  get map(): ArchMap | null {
    const { remote, root } = this.where();
    if (!this.ready || remote === null) return null;
    const held = this.backend.resources.read({ kind: "arch_map", remote, root })?.value;
    return held?.kind === "arch_map" ? held : null;
  }

  get overlay(): ArchOverlay | null {
    const { remote, root } = this.where();
    const pr = this.pr;
    if (pr === null || !this.ready || remote === null) return null;
    const held = this.backend.resources.read({ kind: "arch_overlay", remote, root, pr })?.value;
    return held?.kind === "arch_overlay" ? held : null;
  }

  get compare(): ArchCompare | null {
    return this.compareOn ? (this.map?.compare ?? null) : null;
  }

  get compareAsked(): boolean {
    const commit = this.map?.commit ?? null;
    return this.compareOn && commit !== null && this.comparedAt === commit;
  }

  choosePr(pr: number | null): void {
    const choice = this.map?.prs.find((held) => held.number === pr);
    this.pr = choice?.available ? choice.number : null;
  }

  get canCompare(): boolean {
    const map = this.map;
    if (!this.compareOn || !map?.release) return false;
    const compare = map.compare;
    if (compare) return compare.error !== null && !compare.extracting;
    return !this.compareAsked;
  }

  toggleDocs(): void {
    this.docs = !this.docs;
  }

  toggleCompare(): Promise<void> {
    this.compareOn = !this.compareOn;
    const map = this.map;
    if (!this.compareOn || !map?.release || map.compare || this.compareAsked) return Promise.resolve();
    return this.compareAgain();
  }

  async compareAgain(): Promise<void> {
    const map = this.map;
    if (!map?.release) return;
    this.comparedAt = map.commit;
    const sent = await this.run({ kind: "compare_arch", root: this.where().root, otherRef: map.release });
    if (!sent) this.comparedAt = null;
  }

  async extract(): Promise<void> {
    await this.run({ kind: "extract_arch", root: this.where().root });
  }

  async importJson(json: string): Promise<void> {
    await this.run({ kind: "import_arch", root: this.where().root, json });
  }

  private async run(command: Command): Promise<boolean> {
    this.failure = null;
    try {
      await this.backend.resources.send(command);
      return true;
    } catch (error) {
      this.failure = errorText(error);
      return false;
    }
  }
}
