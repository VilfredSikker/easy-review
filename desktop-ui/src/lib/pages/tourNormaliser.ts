import { createContext } from "svelte";
import type { Ack } from "$lib/protocol/generated/Ack";
import type { Command } from "$lib/protocol/generated/Command";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { TabRow } from "$lib/protocol/generated/TabRow";
import { annotationsKey } from "$lib/stores/annotationsAdapter";

export interface TourNormaliserDeps {
  resources: {
    load: (key: ResourceKey) => Promise<Resource | undefined>;
    send: (command: Command) => Promise<Ack>;
  };
  onTourPage: (tab: TabKey) => boolean;
  toasts: { error: (message: string) => void };
  log: (message: string) => void;
}

export const [getTourNormaliser, setTourNormaliser] = createContext<TourNormaliser>();

export function normalisedMode(row: TabRow, tourScope: string | null): Command {
  if (tourScope === "pr" && row.pr_number !== null) {
    return { kind: "set_diff_mode", tab: row.key, mode: "pr_diff", prNumber: row.pr_number };
  }
  return { kind: "set_diff_mode", tab: row.key, mode: "branch", prNumber: null };
}

export class TourNormaliser {
  private readonly seen = new Set<TabKey>();

  constructor(private readonly deps: TourNormaliserDeps) {}

  sighted(row: TabRow, value: Resource): void {
    if (value.kind !== "diff" || this.seen.has(row.key)) return;
    this.seen.add(row.key);
    if (value.mode !== "tour" || this.deps.onTourPage(row.key)) return;
    void this.normalise(row);
  }

  retain(open: ReadonlySet<TabKey>): void {
    for (const key of this.seen) if (!open.has(key)) this.seen.delete(key);
  }

  private async normalise(row: TabRow): Promise<void> {
    try {
      const annotations = await this.deps.resources.load(annotationsKey(row.key));
      const scope = annotations?.kind === "annotations" ? annotations.tour.scope : null;
      await this.deps.resources.send(normalisedMode(row, scope));
    } catch (e) {
      this.deps.log(e && typeof e === "object" && "message" in e ? String(e.message) : String(e));
      this.deps.toasts.error("The tab's diff source did not change. The log has the details.");
    }
  }
}
