import type { Ack } from "$lib/protocol/generated/Ack";
import type { ArchCompare } from "$lib/protocol/generated/ArchCompare";
import type { ArchFiles } from "$lib/protocol/generated/ArchFiles";
import type { ArchInside } from "$lib/protocol/generated/ArchInside";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
import type { Command } from "$lib/protocol/generated/Command";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { errorText } from "$lib/stores/settingsAdapter";
import type { MapLens } from "./archState";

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

export interface ArchShown {
  lens: MapLens;
  pr: number | null;
}

const PLAIN: ArchShown = { lens: "map", pr: null };

export class ArchView {
  comparedAt = $state<string | null>(null);
  failure = $state<string | null>(null);
  marked = $state<string | null>(null);

  constructor(
    private readonly backend: ArchBackend,
    private readonly where: () => ArchWhere,
    private readonly shown: () => ArchShown = () => PLAIN,
  ) {}

  get docs(): boolean {
    return this.shown().lens === "docs";
  }

  get compareOn(): boolean {
    return this.shown().lens === "release";
  }

  get pr(): number | null {
    const { lens, pr } = this.shown();
    if (lens !== "pr" || pr === null) return null;
    return this.map?.prs.some((held) => held.number === pr && held.available) ? pr : null;
  }

  firstPr(): number | null {
    return this.map?.prs.find((held) => held.available)?.number ?? null;
  }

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

  files(query: string | null): ArchFiles | null {
    const { remote, root } = this.where();
    if (query === null || !this.ready || remote === null) return null;
    const held = this.backend.resources.read({ kind: "arch_files", remote, root, query })?.value;
    return held?.kind === "arch_files" ? held : null;
  }

  inside(part: string | null): ArchInside | null {
    const { remote, root } = this.where();
    if (part === null || !this.ready || remote === null) return null;
    const held = this.backend.resources.read({ kind: "arch_part", remote, root, part })?.value;
    return held?.kind === "arch_part" ? held : null;
  }

  get compare(): ArchCompare | null {
    return this.compareOn ? (this.map?.compare ?? null) : null;
  }

  get compareAsked(): boolean {
    const commit = this.map?.commit ?? null;
    return this.compareOn && commit !== null && this.comparedAt === commit;
  }

  get canCompare(): boolean {
    const map = this.map;
    if (!this.compareOn || !map?.release) return false;
    const compare = map.compare;
    if (compare) return compare.error !== null && !compare.extracting;
    return !this.compareAsked;
  }

  askCompare(): Promise<void> {
    const map = this.map;
    if (!map?.release || map.compare || (map.commit !== null && this.comparedAt === map.commit)) return Promise.resolve();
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

  async refreshDocs(docIds: string[]): Promise<void> {
    const { remote, root } = this.where();
    if (remote === null || docIds.length === 0) return;
    await this.run({ kind: "refresh_knowledge", remote, root, docIds });
  }

  async markOnPurpose(from: string, to: string): Promise<void> {
    this.marked = null;
    if (await this.run({ kind: "mark_arch_exception", root: this.where().root, from, to })) this.marked = `${from}>${to}`;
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
