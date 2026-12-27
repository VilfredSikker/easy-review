<script module lang="ts">
  import { ThumbnailCache } from "$lib/components/browserThumbnails";

  const thumbnailCache = new ThumbnailCache();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- de-dupes in-flight requests, never rendered
  const requestedAssets = new Set<string>();
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { readBrowserAsset } from "$lib/stores/annotationReads";
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { holdBrowserAnnotations } from "$lib/stores/annotationsResource.svelte";
  import { browser } from "$lib/stores/browser.svelte";
  import { browserView } from "$lib/stores/tabsResource.svelte";
  import { pageKey, urlPath } from "$lib/stores/browserUrl";
  import { detached, pageAnnotations } from "$lib/browserMarkers";
  import type { BrowserAnnotationImage } from "$lib/protocol/generated/BrowserAnnotationImage";
  import Card from "$lib/components/ui/Card.svelte";
  import SectionLabel from "$lib/components/ui/SectionLabel.svelte";

  const list = $derived.by(() => {
    holdBrowserAnnotations();
    return pageView.current?.browser_annotations ?? null;
  });
  const loadError = $derived(list?.error ?? null);

  const annotations = $derived.by(() => {
    if (!browser.open) return [];
    return pageAnnotations(list?.rows ?? [], browser.url);
  });

  const pageLabel = $derived(urlPath(pageKey(browser.url) || browser.url));

  const thumbs = $state<Record<string, string>>({});

  function assetOf(image: BrowserAnnotationImage): string | null {
    return image.status === "captured" ? image.assetId : null;
  }

  function ensureThumb(assetId: string | null) {
    if (!assetId || thumbs[assetId]) return;
    const cached = thumbnailCache.get(assetId);
    if (cached) {
      thumbs[assetId] = cached;
      return;
    }
    if (requestedAssets.has(assetId)) return;
    requestedAssets.add(assetId);
    readBrowserAsset(assetId)
      .then((dataUrl) => {
        if (dataUrl) {
          thumbnailCache.set(assetId, dataUrl);
          thumbs[assetId] = dataUrl;
        }
      })
      .catch(() => {})
      .finally(() => {
        requestedAssets.delete(assetId);
      });
  }

  function dropThumbsOutside(live: readonly string[]) {
    for (const assetId of Object.keys(thumbs)) {
      if (!live.includes(assetId)) delete thumbs[assetId];
    }
  }

  $effect(() => {
    const live: string[] = [];
    for (const a of annotations) {
      const assetId = assetOf(a.image);
      if (assetId) live.push(assetId);
      ensureThumb(assetId);
    }
    untrack(() => dropThumbsOutside(live));
  });

  function onCurrentOrigin(path: string): string | null {
    try {
      const current = new URL(pageKey(browser.url || "http://localhost:5173"));
      return `${current.protocol}//${current.host}${path}`;
    } catch {
      return null;
    }
  }

  async function revealNote(id: string, url: string) {
    const tab = browserView.tab;
    const target = url.startsWith("/") ? onCurrentOrigin(url) : url;
    if (target === null) return;
    if (target.startsWith("http")) await browser.openUrl(target, "split", tab);
    else await browser.setLayout("split", tab);
    browser.revealMarkerId = id;
  }

  function remove(id: string) {
    if (browser.revealMarkerId === id) browser.revealMarkerId = null;
    void app.cmd("delete_browser_annotation", { id });
  }
</script>

{#if loadError !== null}
  <Card>
    <div id="browser-annotations-card"></div>
    <SectionLabel>Browser annotations</SectionLabel>
    <div class="mt-2 text-[11px] text-error" role="alert" data-testid="browser-annotations-error">
      Browser annotations could not be loaded: {loadError}
    </div>
  </Card>
{:else if annotations.length > 0}
  <Card>
    <div id="browser-annotations-card"></div>
    <SectionLabel>Browser annotations · {annotations.length}</SectionLabel>
    {#if browser.open && pageLabel}
      <div class="text-[10px] uppercase tracking-wider text-muted mono truncate mt-1" title={browser.url}>
        {pageLabel}
      </div>
    {/if}
    <ul class="mt-2 space-y-2">
      {#each annotations as a (a.id)}
        {@const assetId = assetOf(a.image)}
        <li
          id={`browser-ann-${a.id}`}
          class="rounded border border-hairline p-2 transition-colors {browser.revealMarkerId === a.id ? 'bg-hover' : ''}"
        >
          <button
            type="button"
            class="w-full text-left"
            onclick={() => revealNote(a.id, a.pageUrl)}
          >
            <div class="flex items-center gap-2">
              <span class="rounded-full bg-accent text-on-accent text-[10px] w-5 h-5 inline-flex items-center justify-center font-bold shrink-0">
                {a.number}
              </span>
              {#if detached(a)}
                <span class="text-[10px] text-warning">detached</span>
              {/if}
            </div>
            {#if a.locator}
              <div class="mt-1 text-[10px] text-muted mono truncate" title={a.locator.selector}>
                {a.target.description ?? a.locator.selector}
              </div>
            {:else if a.target.description}
              <div class="mt-1 text-[10px] text-muted truncate" title={a.target.description}>
                {a.target.description}
              </div>
            {/if}
            <div class="mt-1 text-sm text-fg-2 whitespace-pre-wrap">{a.text}</div>
            {#if assetId}
              {@const thumb = thumbs[assetId]}
              {#if thumb}
                <img
                  src={thumb}
                  alt="Screenshot attached to annotation"
                  class="mt-2 max-h-32 w-auto rounded border border-hairline object-contain"
                />
              {:else}
                <div class="mt-2 text-[10px] text-muted italic">loading screenshot…</div>
              {/if}
            {:else if a.image.status === "unavailable"}
              <div class="mt-2 text-[10px] text-muted italic">Screenshot unavailable: {a.image.reason}</div>
            {/if}
          </button>
          <div class="mt-1 flex justify-end">
            <button
              type="button"
              class="text-[11px] text-muted hover:text-fg"
              onclick={() => remove(a.id)}
              aria-label="Delete annotation"
            >
              Delete
            </button>
          </div>
        </li>
      {/each}
    </ul>
  </Card>
{/if}
