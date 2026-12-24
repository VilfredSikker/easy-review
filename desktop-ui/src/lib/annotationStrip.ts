import { SvelteMap } from "svelte/reactivity";
import type { Ack } from "$lib/protocol/generated/Ack";
import type { BrowserAnchor } from "$lib/protocol/generated/BrowserAnchor";
import type { BrowserAnchorState } from "$lib/protocol/generated/BrowserAnchorState";
import type { BrowserDraftTarget } from "$lib/protocol/generated/BrowserDraftTarget";
import type { BrowserDraftView } from "$lib/protocol/generated/BrowserDraftView";
import type { BrowserRuntimeMessage } from "$lib/protocol/generated/BrowserRuntimeMessage";
import type { Command } from "$lib/protocol/generated/Command";
import type { PaintedView } from "$lib/protocol/generated/PaintedView";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabKey } from "$lib/protocol/generated/TabKey";

export const MAX_NOTE_BYTES = 8 * 1024;
export const SELECTION_ANCHOR = "selection";
export const STRIP_HINT = "Click to select, drag for a region, hold Space to use the page";

const encoder = new TextEncoder();

export function noteBytes(text: string): number {
  return encoder.encode(text).length;
}

export type Viewport = { width: number; height: number };

export function selectionTarget(message: BrowserRuntimeMessage, viewport: Viewport): BrowserDraftTarget | null {
  const body = message.message.body;
  const size = { width: Math.max(0, Math.round(viewport.width)), height: Math.max(0, Math.round(viewport.height)) };
  if (body.kind === "select") {
    const { locator, description, rect, dom_context } = body.payload.target;
    return { locator, description, rect, dom_context, limitation: null, viewport: size };
  }
  if (body.kind === "region_select") {
    const { rect, limitation } = body.payload;
    return { locator: null, description: null, rect, dom_context: null, limitation, viewport: size };
  }
  return null;
}

export function targetLabel(target: BrowserDraftTarget): string {
  if (target.description) return target.description;
  if (target.locator) return target.locator.selector;
  if (target.limitation === "cross_origin_frame") return "Region inside another site's frame";
  if (target.limitation === "closed_shadow_root") return "Region inside a closed component";
  return "Region";
}

export function selectionState(updates: readonly BrowserAnchor[]): BrowserAnchorState | null {
  const mine = updates.filter((update) => update.id === SELECTION_ANCHOR);
  return mine.length === 0 ? null : mine[mine.length - 1].state;
}

export function targetLost(state: BrowserAnchorState | null): boolean {
  return state === "missing" || state === "ambiguous";
}

export type StripTab = {
  collapsed: boolean;
  replacing: { target: BrowserDraftTarget; generation: number; document: number } | null;
  opening: boolean;
  saving: boolean;
  error: string | null;
  targetState: BrowserAnchorState | null;
  focus: number;
};

const IDLE: StripTab = {
  collapsed: false,
  replacing: null,
  opening: false,
  saving: false,
  error: null,
  targetState: null,
  focus: 0,
};

export type EscapeStep = "keep_target" | "collapse" | "exit";

export interface StripDeps {
  send: (command: Command) => Promise<Ack>;
  whenAt: (key: ResourceKey, version: number) => Promise<void>;
  painted: (tab: TabKey) => PaintedView | null;
  page: () => string;
  focusShell: () => Promise<void>;
  clearSelection: (tab: TabKey) => void;
  exitAnnotate: (tab: TabKey) => void;
}

function errorText(e: unknown): string {
  if (typeof e === "object" && e !== null && typeof (e as { message?: unknown }).message === "string") {
    return (e as { message: string }).message;
  }
  return String(e);
}

export class AnnotationStrip {
  private readonly texts = new SvelteMap<TabKey, string>();
  private readonly tabs = new SvelteMap<TabKey, StripTab>();

  constructor(private readonly deps: StripDeps) {}

  text(tab: TabKey): string {
    return this.texts.get(tab) ?? "";
  }

  setText(tab: TabKey, text: string): void {
    if (text === "") this.texts.delete(tab);
    else this.texts.set(tab, text);
  }

  state(tab: TabKey): StripTab {
    return this.tabs.get(tab) ?? IDLE;
  }

  private patch(tab: TabKey, change: Partial<StripTab>): void {
    this.tabs.set(tab, { ...this.state(tab), ...change });
  }

  private async settled(ack: Ack): Promise<void> {
    await Promise.all(ack.changed.map(({ key, version }) => this.deps.whenAt(key, version)));
  }

  async select(
    tab: TabKey,
    message: BrowserRuntimeMessage,
    target: BrowserDraftTarget,
    draft: BrowserDraftView | null,
  ): Promise<"opened" | "asked" | "refused" | "busy"> {
    const at = { generation: message.generation, document: message.document };
    if (this.state(tab).opening) return "busy";
    if (draft !== null) {
      this.patch(tab, { replacing: { target, ...at }, collapsed: false });
      return "asked";
    }
    return this.open(tab, target, at, false);
  }

  private async open(
    tab: TabKey,
    target: BrowserDraftTarget,
    at: { generation: number; document: number },
    replace: boolean,
  ): Promise<"opened" | "refused"> {
    const view = this.deps.painted(tab);
    if (view === null) return "refused";
    this.patch(tab, { opening: true });
    try {
      const ack = await this.deps.send({
        kind: "open_browser_draft",
        tab,
        view,
        generation: at.generation,
        document: at.document,
        page: this.deps.page(),
        target,
        replace,
      });
      await this.settled(ack);
    } catch (e) {
      console.warn("[er] the note did not open", errorText(e));
      this.patch(tab, { opening: false, replacing: null });
      return "refused";
    }
    const focus = this.state(tab).focus + 1;
    this.patch(tab, { ...IDLE, targetState: "resolved", focus });
    await this.deps.focusShell().catch(() => {});
    return "opened";
  }

  async replace(tab: TabKey): Promise<"opened" | "refused"> {
    const pending = this.state(tab).replacing;
    if (pending === null) return "refused";
    return this.open(tab, pending.target, pending, true);
  }

  keep(tab: TabKey): void {
    if (this.state(tab).replacing === null) return;
    this.patch(tab, { replacing: null });
    this.deps.clearSelection(tab);
  }

  async discard(tab: TabKey, draft: BrowserDraftView | null): Promise<void> {
    this.texts.delete(tab);
    this.tabs.delete(tab);
    this.deps.clearSelection(tab);
    if (draft === null) return;
    try {
      await this.settled(await this.deps.send({ kind: "discard_browser_draft", tab, draft: draft.draft }));
    } catch (e) {
      console.warn("[er] the note was not discarded", errorText(e));
    }
  }

  async save(tab: TabKey, draft: BrowserDraftView): Promise<boolean> {
    const text = this.text(tab);
    if (this.state(tab).saving || text.trim() === "") return false;
    if (noteBytes(text) > MAX_NOTE_BYTES) {
      this.patch(tab, { error: "The note is over 8 KiB" });
      return false;
    }
    const view = this.deps.painted(tab);
    if (view === null) {
      this.patch(tab, { error: "The comments have not loaded yet" });
      return false;
    }
    this.patch(tab, { saving: true, error: null });
    try {
      const ack = await this.deps.send({ kind: "save_browser_draft", tab, view, draft: draft.draft, text });
      await this.settled(ack);
    } catch (e) {
      this.patch(tab, { saving: false, error: errorText(e) });
      return false;
    }
    this.texts.delete(tab);
    this.tabs.delete(tab);
    this.deps.clearSelection(tab);
    return true;
  }

  escape(tab: TabKey, draft: BrowserDraftView | null): EscapeStep {
    const state = this.state(tab);
    if (state.replacing !== null) {
      this.keep(tab);
      return "keep_target";
    }
    if (draft !== null && !state.collapsed) {
      this.patch(tab, { collapsed: true });
      return "collapse";
    }
    this.deps.exitAnnotate(tab);
    return "exit";
  }

  expand(tab: TabKey): void {
    const focus = this.state(tab).focus + 1;
    this.patch(tab, { collapsed: false, focus });
  }

  anchors(tab: TabKey, message: BrowserRuntimeMessage, draft: BrowserDraftView | null): void {
    if (draft === null || draft.generation !== message.generation || draft.document !== message.document) return;
    const body = message.message.body;
    if (body.kind !== "anchor_update") return;
    const state = selectionState(body.payload.updates);
    if (state !== null) this.patch(tab, { targetState: state });
  }
}
