import { untrack } from 'svelte';
import { ImagePreviewCache, type ImagePreviewResponse } from '$lib/imagePreview';
import type { PageView, FileView } from '$lib/pageTypes';

/** Reads from the active tab's content; null when no tab is open. */
let routed: (path: string, context: string) => Promise<ImagePreviewResponse> | null = () => null;
const cache = new ImagePreviewCache((path, context) => routed(path, context) ?? Promise.reject(new Error('no tab is open')));
export const imagePreview = {
  route: (read: typeof routed) => { routed = read; },
  sync: (snap: PageView | null) => untrack(() => cache.sync(snap)),
  requestKey: (snap: PageView, file: FileView) => cache.requestKey(snap, file),
  load: (snap: PageView, file: FileView, retry = false) => untrack(() => cache.load(snap, file, retry)),
};
