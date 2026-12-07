import { SvelteMap } from "svelte/reactivity";
import type { Command } from "$lib/protocol/generated/Command";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { TabReviewed } from "$lib/protocol/generated/TabReviewed";
import type { FileView, PageView } from "$lib/pageTypes";
import type { ResourceStore } from "./resourceStore";

export function reviewedKey(tab: TabKey): ResourceKey {
  return { kind: "reviewed", tab };
}

type Args = Record<string, unknown>;

interface ReviewedAdapterDeps {
  store: Pick<ResourceStore, "get" | "send" | "whenAt">;
  activeKey: () => TabKey | null;
  /** Whether `diff(tab)` is held for the active key, so the rows the page draws are that tab's, in every mode. */
  rowsHeld: () => boolean;
}

/** A tab key is a number, so the first `|` ends it. */
function pendingId(tab: TabKey, path: string): string {
  return `${tab}|${path}`;
}

/**
 * The active tab's reviewed marks and counts, from `reviewed(tab)`. The
 * server counts (A8); a click's
 * checkmark shows at once and stays pending until its `Ack`'s versions are
 * held, and a refused write takes it back. A single-file write waits for both
 * `reviewed(tab)` and `diff(tab)`: the two are fetched on their own, and until
 * both are held the rows the page draws can be the tab the registry left, so a
 * click there would send the new tab's key with the old tab's path, and `r`
 * could read the wrong direction from the old tab's mark.
 */
const flips = new WeakMap<FileView, FileView>();

function flipped(file: FileView, reviewed: boolean): FileView {
  const held = flips.get(file);
  if (held?.reviewed === reviewed) return held;
  const next = { ...file, reviewed };
  flips.set(file, next);
  return next;
}

export class ReviewedAdapter {
  /** The checkmarks painted and not yet acknowledged; `click` tells one click's paint from a later one's. */
  private readonly pending = new SvelteMap<string, { reviewed: boolean; click: object }>();

  constructor(private readonly deps: ReviewedAdapterDeps) {}

  private marked: { held: TabReviewed; paths: Set<string> } | null = null;

  private markedPaths(held: TabReviewed): Set<string> {
    if (this.marked?.held !== held) this.marked = { held, paths: new Set(held.paths) };
    return this.marked.paths;
  }

  held(): TabReviewed | null {
    const key = this.deps.activeKey();
    if (key === null) return null;
    const value = this.deps.store.get(reviewedKey(key))?.value;
    return value?.kind === "reviewed" ? value : null;
  }

  overlay(snap: PageView): PageView {
    const tab = this.deps.activeKey();
    const held = this.held();
    if (tab === null || (!held && this.pending.size === 0)) return snap;
    const marked = held ? this.markedPaths(held) : null;
    const files = snap.files.map((file) => {
      const reviewed = this.pending.get(pendingId(tab, file.path))?.reviewed ?? marked?.has(file.path) ?? file.reviewed;
      return reviewed === file.reviewed ? file : flipped(file, reviewed);
    });
    return marked && held ? { ...snap, files, reviewed_count: held.reviewed_count } : { ...snap, files };
  }

  /**
   * A reviewed write goes through `er_send` keyed to the active tab, and a
   * bulk review also names the view `reviewed(tab)` was read in; null for any
   * other command.
   */
  route(command: string, args: Args = {}): Promise<void> | null {
    const tab = this.deps.activeKey();
    if (tab === null) return null;
    switch (command) {
      case "mark_reviewed":
      case "unmark_reviewed":
        return this.mark(tab, String(args.path ?? ""), command === "mark_reviewed");
      case "toggle_reviewed":
        return this.mark(tab, String(args.path ?? ""), null);
      case "bulk_review_pillar":
      case "unbulk_review_pillar":
        return this.bulk(tab, String(args.pillarId ?? args.pillar_id ?? ""), command === "bulk_review_pillar");
      default:
        return null;
    }
  }

  private shows(tab: TabKey, path: string): boolean {
    const pending = this.pending.get(pendingId(tab, path));
    if (pending) return pending.reviewed;
    return this.held()?.paths.includes(path) ?? false;
  }

  private async mark(tab: TabKey, path: string, wanted: boolean | null): Promise<void> {
    if (!path) return;
    if (!this.held()) throw new Error("The reviewed marks have not loaded yet");
    if (!this.deps.rowsHeld()) throw new Error("The active tab's files have not loaded yet");
    const reviewed = wanted ?? !this.shows(tab, path);
    if (wanted !== null && this.shows(tab, path) === wanted) return;
    const id = pendingId(tab, path);
    const click = {};
    this.pending.set(id, { reviewed, click });
    const command: Command =
      wanted === null ? { kind: "toggle_reviewed", tab, path } : { kind: "mark_reviewed", tab, path, reviewed };
    try {
      await this.send(command);
    } finally {
      if (this.pending.get(id)?.click === click) this.pending.delete(id);
    }
  }

  private bulk(tab: TabKey, pillarId: string, reviewed: boolean): Promise<void> {
    const view = this.held()?.view;
    if (!view) return Promise.reject(new Error("The reviewed marks have not loaded yet"));
    return this.send({ kind: "bulk_review_pillar", tab, view, pillarId, reviewed });
  }

  private async send(command: Command): Promise<void> {
    let ack;
    try {
      ack = await this.deps.store.send(command);
    } catch (e) {
      throw new Error((e as { message?: string }).message ?? String(e), { cause: e });
    }
    await Promise.all(ack.changed.map(({ key, version }) => this.deps.store.whenAt(key, version)));
  }
}
