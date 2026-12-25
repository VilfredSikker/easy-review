import type { BrowserAnchor } from "$lib/protocol/generated/BrowserAnchor";
import type { BrowserAnnotationAnchor } from "$lib/protocol/generated/BrowserAnnotationAnchor";
import type { BrowserAnnotationPage } from "$lib/protocol/generated/BrowserAnnotationPage";
import type { BrowserAnnotationRow } from "$lib/protocol/generated/BrowserAnnotationRow";
import type { BrowserMarker } from "$lib/protocol/generated/BrowserMarker";
import type { BrowserRuntimeMessage } from "$lib/protocol/generated/BrowserRuntimeMessage";
import type { HostMessage } from "$lib/protocol/generated/HostMessage";
import { annotationMatchesPage } from "$lib/stores/browserUrl";

type Saved = Pick<BrowserAnnotationRow, "id" | "number" | "pageUrl" | "locator" | "resolution">;

export function detached(row: Pick<BrowserAnnotationRow, "resolution">): boolean {
  return row.resolution.status !== "resolved";
}

export function pageAnnotations<T extends Pick<Saved, "pageUrl">>(all: readonly T[], url: string): T[] {
  const page = url.trim();
  if (!page) return [];
  return all.filter((a) => annotationMatchesPage(a.pageUrl, page));
}

export function pagesOf(rows: readonly Pick<BrowserAnnotationRow, "page">[]): BrowserAnnotationPage[] {
  const seen = new Map<string, BrowserAnnotationPage>();
  for (const { page } of rows) seen.set(JSON.stringify([page.origin, page.path, page.query, page.hashRoute]), page);
  return [...seen.values()];
}

export function markerItems(all: readonly Omit<Saved, "resolution">[], url: string): BrowserMarker[] {
  return pageAnnotations(all, url).flatMap((a) =>
    a.locator
      ? [
          {
            id: a.id,
            number: a.number,
            locator: {
              selector: a.locator.selector,
              frame_chain: a.locator.frameChain,
              shadow_chain: a.locator.shadowChain,
              fingerprint: a.locator.fingerprint,
            },
          },
        ]
      : [],
  );
}

export function markersMessage(doc: string, items: BrowserMarker[]): HostMessage {
  return { kind: "markers", v: 1, doc, payload: { items } };
}

export function documentToken(message: Pick<BrowserRuntimeMessage, "generation" | "document">): string {
  return `${message.generation}.${message.document}`;
}

export function runtimeDocument(message: Pick<BrowserRuntimeMessage, "tab" | "generation" | "document">): string {
  return `${message.tab}.${documentToken(message)}`;
}

export function scrollToMarkerMessage(doc: string, id: string): HostMessage {
  return { kind: "scroll_to_marker", v: 1, doc, payload: { id } };
}

export const REANCHOR: HostMessage = { kind: "reanchor", v: 1, payload: {} };

export const SELECTION_CLEARED: HostMessage = { kind: "selection_cleared", v: 1, payload: {} };

export function anchorUpdates(message: BrowserRuntimeMessage): BrowserAnchor[] | null {
  const body = message.message.body;
  return body.kind === "anchor_update" ? body.payload.updates : null;
}

export function staleChanges(
  all: readonly Pick<Saved, "id" | "resolution">[],
  anchors: readonly Pick<BrowserAnchor, "id" | "state">[],
  marked: ReadonlySet<string>,
): BrowserAnnotationAnchor[] {
  const byId = new Map(all.filter((a) => marked.has(a.id)).map((a) => [a.id, a]));
  return anchors.flatMap((anchor) => {
    const saved = byId.get(anchor.id);
    if (!saved || saved.resolution.status === anchor.state) return [];
    return [{ id: anchor.id, status: anchor.state, currentRect: null }];
  });
}

export const STALE_WRITE_MS = 500;

type StaleWriterOptions = {
  annotations: () => readonly Pick<Saved, "id" | "resolution">[];
  write: (updates: BrowserAnnotationAnchor[]) => void;
  delayMs?: number;
  now?: () => number;
};

export function staleWriter({ annotations, write, delayMs = STALE_WRITE_MS, now = Date.now }: StaleWriterOptions) {
  let pending = new Map<string, BrowserAnchor["state"]>();
  let marked: ReadonlySet<string> = new Set();
  let timer: ReturnType<typeof setTimeout> | null = null;
  let last = -Infinity;

  function flush() {
    timer = null;
    const anchors = [...pending].map(([id, state]) => ({ id, state }));
    pending = new Map();
    const changes = staleChanges(annotations(), anchors, marked);
    if (changes.length === 0) return;
    last = now();
    write(changes);
  }

  return {
    offer(anchors: readonly Pick<BrowserAnchor, "id" | "state">[], ids: ReadonlySet<string>) {
      marked = ids;
      for (const anchor of anchors) if (ids.has(anchor.id)) pending.set(anchor.id, anchor.state);
      if (pending.size === 0 || timer !== null) return;
      timer = setTimeout(flush, Math.max(0, last + delayMs - now()));
    },
    cancel() {
      if (timer !== null) clearTimeout(timer);
      timer = null;
      pending = new Map();
    },
  };
}
