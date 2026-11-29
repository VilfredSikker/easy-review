import { untrack } from 'svelte';
import { DocumentPreviewCache, type DocumentViewMode, type PreviewResponse } from '$lib/documentPreviewCache';
import type { PageView, FileSnapshot } from '$lib/pageTypes';
let revision = $state(0);
/** Reads from the active tab's content; null when no tab is open. */
let routed: (path: string, context: string) => Promise<PreviewResponse> | null = () => null;
const cache = new DocumentPreviewCache((path, context) => routed(path, context) ?? Promise.reject(new Error('no tab is open')), () => { revision++; });
export const diffPreview = {
  route: (read: typeof routed) => { routed = read; },
  get revision() { return revision; },
  requestKey: (snap: PageView, file: FileSnapshot) => cache.requestKey(snap, file),
  sync: (snap: PageView | null) => untrack(() => cache.sync(snap)),
  paths: (snap: PageView | null) => { revision; return cache.paths(snap); },
  sidePaths: (snap: PageView | null) => { revision; return cache.sidePaths(snap); },
  state: (key: string) => { revision; return cache.state(key); },
  setMode: (snap: PageView, path: string, mode: DocumentViewMode) => untrack(() => cache.setMode(snap, path, mode)),
  ensureRaw: (snap: PageView, path: string) => untrack(() => cache.ensureRaw(snap, path)),
  load: (snap: PageView, file: FileSnapshot, retry = false) => untrack(() => cache.load(snap, file, retry)),
};
