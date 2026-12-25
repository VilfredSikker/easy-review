<script lang="ts">
  import { annotationStrip } from "$lib/stores/annotationStrip.svelte";
  import {
    MAX_NOTE_BYTES,
    NOT_ISOLATED,
    STRIP_HINT,
    canRecapture,
    canRemoveImage,
    imageView,
    waitsForImage,
    noteBytes,
    targetLabel,
    targetLost,
  } from "$lib/annotationStrip";
  import { readDraftImage } from "$lib/stores/annotationReads";
  import { registerAnnotationStripDismiss } from "$lib/stores/keyboard";
  import type { BrowserDraftView } from "$lib/protocol/generated/BrowserDraftView";
  import type { TabKey } from "$lib/protocol/generated/TabKey";

  interface Props {
    tab: TabKey;
    draft: BrowserDraftView | null;
    count: number;
    isolated: boolean;
  }

  const { tab, draft, count, isolated }: Props = $props();

  let noteEl = $state<HTMLTextAreaElement | null>(null);
  const strip = $derived(annotationStrip.state(tab));
  const text = $derived(annotationStrip.text(tab));
  const bytes = $derived(noteBytes(text));
  const tooLong = $derived(bytes > MAX_NOTE_BYTES);
  const expanded = $derived(draft !== null && !strip.collapsed);
  const lost = $derived(targetLost(strip.targetState));
  const leftover = $derived(draft === null && text !== "");
  const image = $derived(imageView(draft?.image));
  let previews = $state<Record<string, string>>({});

  $effect(() => {
    if (image.kind !== "preview" || previews[image.assetId] !== undefined) return;
    const assetId = image.assetId;
    readDraftImage(tab, assetId).then(
      (url) => {
        previews = { [assetId]: url };
      },
      () => {
        previews = { [assetId]: "" };
      },
    );
  });

  const saveLabel = $derived.by(() => {
    if (strip.saving) return "Saving…";
    return strip.error ? "Retry" : "Save";
  });

  $effect(() => {
    const focus = strip.focus;
    if (focus > 0 && expanded) queueMicrotask(() => noteEl?.focus());
  });

  $effect(() => {
    if (!expanded && strip.replacing === null) return;
    registerAnnotationStripDismiss(() => annotationStrip.escape(tab, draft));
    return () => registerAnnotationStripDismiss(null);
  });

  function onNoteKeydown(e: KeyboardEvent) {
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && draft !== null) {
      e.preventDefault();
      e.stopPropagation();
      void annotationStrip.save(tab, draft);
    }
  }

  function save() {
    if (draft !== null) void annotationStrip.save(tab, draft);
  }
</script>

<div
  class="shrink-0 border-t border-hairline bg-surface text-xs"
  role="region"
  aria-label="Annotation strip"
  data-testid="annotation-strip"
>
  <div class="flex items-center gap-2 px-2 py-1 text-muted">
    <span class="truncate min-w-0">{STRIP_HINT}</span>
    <span class="flex-1"></span>
    {#if draft !== null && strip.collapsed}
      <button
        type="button"
        class="px-1.5 py-0.5 rounded bg-hover text-fg hover:opacity-80 shrink-0"
        onclick={() => annotationStrip.expand(tab)}
        data-testid="strip-expand"
      >
        Unsaved note
      </button>
    {/if}
    <span class="mono shrink-0" data-testid="strip-count">{count} {count === 1 ? "note" : "notes"} on this page</span>
  </div>
  {#if !isolated}
    <div class="px-2 pb-1 text-muted truncate" role="note" data-testid="strip-not-isolated">{NOT_ISOLATED}</div>
  {/if}

  {#if strip.replacing !== null}
    <div class="flex items-center gap-2 px-2 py-1 border-t border-hairline" role="alertdialog" aria-label="Replace target?">
      <span class="text-fg">Replace target?</span>
      <span class="truncate min-w-0 text-muted">{targetLabel(strip.replacing.target)}</span>
      <span class="flex-1"></span>
      <button
        type="button"
        class="px-2 py-0.5 rounded bg-accent text-on-accent hover:opacity-90 disabled:opacity-40 shrink-0"
        onclick={() => void annotationStrip.replace(tab)}
        disabled={strip.saving}
        data-testid="strip-replace"
      >
        Replace
      </button>
      <button
        type="button"
        class="px-2 py-0.5 rounded hover:bg-hover text-muted hover:text-fg shrink-0"
        onclick={() => annotationStrip.keep(tab)}
        data-testid="strip-keep"
      >
        Keep
      </button>
    </div>
  {/if}

  {#if expanded && draft !== null}
    <div class="flex flex-col gap-1 px-2 py-1.5 border-t border-hairline">
      <div class="flex items-center gap-2 min-w-0">
        <span
          class="rounded-full bg-accent text-on-accent px-1.5 font-mono text-[10px] leading-4 shrink-0"
          data-testid="strip-new"
        >new</span>
        <span class="truncate min-w-0 text-fg-2" title={targetLabel(draft.target)} data-testid="strip-target">
          {targetLabel(draft.target)}
        </span>
      </div>
      {#if lost}
        <div class="text-warning" role="status" data-testid="strip-lost">Target no longer on page</div>
      {/if}
      <textarea
        bind:this={noteEl}
        value={text}
        oninput={(e) => annotationStrip.setText(tab, e.currentTarget.value)}
        onkeydown={onNoteKeydown}
        rows="3"
        class="w-full resize-none rounded border border-hairline bg-bg px-2 py-1 text-sm text-fg outline-none focus:ring-1 focus:ring-accent/50"
        placeholder="Leave a note for the agent"
        aria-label="Note"
        data-testid="strip-note"
      ></textarea>
      <div class="flex items-center gap-2 min-w-0" data-testid="strip-image">
        {#if image.kind === "preview"}
          {#if previews[image.assetId]}
            <img
              src={previews[image.assetId]}
              alt="Screenshot of the target"
              class="max-h-24 max-w-[50%] rounded border border-hairline object-contain"
              data-testid="strip-preview"
            />
          {:else}
            <span class="text-muted">Loading screenshot…</span>
          {/if}
        {:else if image.kind === "capturing"}
          <span class="text-muted" role="status">Taking screenshot…</span>
        {:else if image.kind === "unavailable"}
          <span class="text-muted truncate min-w-0" role="status" data-testid="strip-image-reason">No screenshot: {image.reason}</span>
        {:else if image.kind === "unsupported"}
          <span class="text-muted truncate min-w-0" role="status" data-testid="strip-image-unsupported">{image.reason}</span>
        {:else}
          <span class="text-muted">No screenshot</span>
        {/if}
        <span class="flex-1"></span>
        {#if canRemoveImage(image)}
          <button
            type="button"
            class="px-2 py-0.5 rounded hover:bg-hover text-muted hover:text-fg shrink-0 disabled:opacity-40"
            onclick={() => void annotationStrip.removeImage(tab, draft)}
            disabled={strip.saving}
            data-testid="strip-remove-image"
          >
            Remove image
          </button>
        {/if}
        {#if canRecapture(image) && strip.replacing === null}
          <button
            type="button"
            class="px-2 py-0.5 rounded hover:bg-hover text-muted hover:text-fg shrink-0 disabled:opacity-40"
            onclick={() => void annotationStrip.recapture(tab, draft)}
            disabled={strip.saving}
            data-testid="strip-recapture"
          >
            Recapture
          </button>
        {/if}
      </div>
      {#if strip.error}
        <div class="text-error" role="alert" data-testid="strip-error">{strip.error}</div>
      {/if}
      <div class="flex items-center gap-2">
        {#if tooLong}
          <span class="text-error">The note is over 8 KiB</span>
        {/if}
        <span class="flex-1"></span>
        <button
          type="button"
          class="px-2 py-0.5 rounded hover:bg-hover text-muted hover:text-fg"
          onclick={() => annotationStrip.escape(tab, draft)}
          data-testid="strip-cancel"
        >
          Cancel
        </button>
        <button
          type="button"
          class="px-2 py-0.5 rounded hover:bg-hover text-muted hover:text-error disabled:opacity-40"
          onclick={() => void annotationStrip.discard(tab, draft)}
          disabled={strip.saving}
          data-testid="strip-discard"
        >
          Discard
        </button>
        <button
          type="button"
          class="px-2 py-0.5 rounded bg-accent text-on-accent hover:opacity-90 disabled:opacity-40"
          onclick={save}
          disabled={strip.saving || text.trim() === "" || tooLong || waitsForImage(image)}
          data-testid="strip-save"
        >
          {saveLabel}
        </button>
      </div>
    </div>
  {:else if leftover}
    <div class="flex items-center gap-2 px-2 py-1 border-t border-hairline text-muted" role="status">
      <span class="truncate min-w-0">The page changed. Select the target again; your note is kept.</span>
      <span class="flex-1"></span>
      <button
        type="button"
        class="px-2 py-0.5 rounded hover:bg-hover hover:text-error shrink-0"
        onclick={() => void annotationStrip.discard(tab, null)}
        data-testid="strip-drop-text"
      >
        Discard note
      </button>
    </div>
  {/if}
</div>
