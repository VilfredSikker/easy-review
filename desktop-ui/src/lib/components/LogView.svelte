<script lang="ts">
  import type { Log, LogItemKind, LogStatus } from "$lib/types";
  import { app } from "$lib/stores/app.svelte";
  import { arena } from "$lib/stores/arena.svelte";
  import { commandPalette } from "$lib/stores/commandPalette.svelte";
  import { logResource } from "$lib/stores/logResource.svelte";
  import MarkdownText from "$lib/components/ui/MarkdownText.svelte";
  import { timeAgo } from "$lib/time";
  import {
    ITEM_KIND_LABEL,
    NO_SAVED_CODE,
    STATUS_LABEL,
    commitSubject,
    entryKey,
    eventLabel,
    isClosed,
    isItem,
    itemHeadline,
    itemLocation,
    linkedItemLabel,
    logItems,
    logKeyAction,
    logStatusCounts,
    selectedItem,
    shortSha,
    statusSummary,
    stepSelection,
  } from "$lib/logView";

  interface Props {
    logOverride?: Log | null;
  }

  const { logOverride }: Props = $props();

  const log = $derived(logOverride !== undefined ? logOverride : logResource.log);
  const loading = $derived(logOverride === undefined && logResource.loading);
  const entries = $derived(log?.entries ?? []);
  const items = $derived(logItems(log));
  const summary = $derived(statusSummary(logStatusCounts(items)));

  let chosen = $state<string | null>(null);
  const selected = $derived(selectedItem(items, chosen));

  const KIND_TEXT: Record<LogItemKind, string> = {
    comment: "text-comment bg-comment/14",
    question: "text-question bg-question/14",
    note: "text-note bg-note/14",
    finding: "text-ai bg-ai/14",
  };
  const STATUS_TEXT: Record<LogStatus, string> = {
    open: "text-fg-2 border-border",
    changed_since: "text-emphasis border-emphasis/40",
    resolved: "text-success border-success/40",
    dismissed: "text-fg-3 border-hairline",
    detached: "text-warning border-warning/40",
  };
  const SEV_TEXT: Record<string, string> = { high: "text-risk-high", med: "text-risk-med", low: "text-risk-low" };

  const LINKED_ITEMS_SHOWN = 3;
  let expandedCommit = $state<string | null>(null);

  function choose(id: string) {
    chosen = id;
    document.getElementById(`log-item-${id}`)?.scrollIntoView({ block: "nearest" });
  }

  function step(delta: number) {
    const next = stepSelection(items, selected?.id ?? null, delta);
    if (next !== null) choose(next);
  }

  $effect(() => {
    function onKeydown(e: KeyboardEvent) {
      const blocked =
        app.mainView !== "log" ||
        commandPalette.open ||
        arena.overlayOpen ||
        app.showEmptyState ||
        document.querySelector("[data-modal]") !== null;
      const action = logKeyAction(e, e.target as HTMLElement | null, blocked);
      if (action === null) return;
      if (action === "back") app.setMainView("diff");
      else step(action === "next" ? 1 : -1);
      e.preventDefault();
    }
    window.addEventListener("keydown", onKeydown);
    return () => window.removeEventListener("keydown", onKeydown);
  });
</script>

{#snippet statusChip(status: LogStatus)}
  <span class="shrink-0 px-1 rounded border text-[10.5px] leading-[15px] {STATUS_TEXT[status]}">{STATUS_LABEL[status]}</span>
{/snippet}

<section class="flex-1 min-w-0 min-h-0 flex flex-col overflow-hidden bg-bg" aria-label="Log">
  <header class="h-10 shrink-0 px-3 border-b border-hairline bg-ink-870 flex items-center gap-2 text-[12.5px]">
    <button type="button" class="px-2 h-6 rounded-[7px] text-fg-3 hover:bg-hover hover:text-fg" onclick={() => app.setMainView("diff")}>‹ Back</button>
    <h2 class="m-0 text-[13px] font-semibold text-fg">Log</h2>
    <span class="text-fg-3 truncate">{items.length} items{summary ? ` · ${summary}` : ""}</span>
    <span class="flex-1"></span>
    <span class="mono text-[11px] text-muted">j/k to move</span>
  </header>

  <div class="flex-1 min-h-0 grid grid-cols-[minmax(18rem,2fr)_minmax(0,3fr)]">
    <div class="min-h-0 overflow-y-auto border-r border-hairline py-1" role="listbox" aria-label="Log items">
      {#each entries as entry (entryKey(entry))}
        {#if isItem(entry)}
          {@const on = selected?.id === entry.id}
          <button
            type="button"
            id="log-item-{entry.id}"
            role="option"
            aria-selected={on}
            data-status={entry.status}
            onclick={() => choose(entry.id)}
            class="w-full grid gap-[2px] px-3 py-[5px] text-left
              {on ? 'bg-row-select shadow-[inset_2px_0_0_var(--color-row-select-edge)]' : 'hover:bg-hover'}
              "
          >
            <span class="flex items-center gap-1.5 min-w-0 text-[11px] text-fg-3">
              <span class="text-[10.5px] font-semibold px-1.5 leading-[17px] rounded shrink-0 {KIND_TEXT[entry.kind]}">{ITEM_KIND_LABEL[entry.kind]}</span>
              {#if entry.severity}
                <span class="shrink-0 mono {SEV_TEXT[entry.severity] ?? ''}">{entry.severity}</span>
              {/if}
              <span class="mono truncate" title={entry.file}>{itemLocation(entry)}</span>
              <span class="ml-auto shrink-0 flex items-center gap-1.5">
                {@render statusChip(entry.status)}
                {#if entry.at}<span title={entry.at}>{timeAgo(entry.at)}</span>{/if}
              </span>
            </span>
            <span class="text-[12.5px] leading-snug truncate {isClosed(entry.status) ? 'text-fg-3' : 'text-fg'} {entry.status === 'resolved' ? 'line-through' : ''}">
              <b class="font-semibold">{entry.author}</b> {itemHeadline(entry)}
            </span>
          </button>
        {:else}
          {@const shown = expandedCommit === entry.sha ? entry.items : entry.items.slice(0, LINKED_ITEMS_SHOWN)}
          <div class="flex items-center gap-1.5 min-w-0 px-3 py-[3px] text-[11px] text-muted" data-commit={entry.sha}>
            <span class="w-1.5 h-1.5 rounded-full shrink-0 bg-ink-300"></span>
            <span class="mono shrink-0 text-fg-3">{entry.short_sha}</span>
            <span class="truncate text-fg-3" title={entry.subject}>{entry.subject}</span>
            {#each shown as id (id)}
              <button
                type="button"
                class="shrink-0 px-1 rounded {selected?.id === id ? 'bg-row-select text-fg' : 'text-fg-2 hover:bg-hover hover:text-fg'}"
                title={id}
                aria-pressed={selected?.id === id}
                data-linked-item={id}
                onclick={() => choose(id)}
              >{linkedItemLabel(items, id)}</button>
            {/each}
            {#if shown.length < entry.items.length}
              <button
                type="button"
                class="shrink-0 px-1 rounded text-fg-2 hover:bg-hover hover:text-fg"
                aria-label="Show {entry.items.length - shown.length} more linked items"
                onclick={() => (expandedCommit = entry.sha)}
              >+{entry.items.length - shown.length}</button>
            {/if}
            <span class="ml-auto shrink-0">{entry.author}{#if entry.at} · <span title={entry.at}>{timeAgo(entry.at)}</span>{/if}</span>
          </div>
        {/if}
      {:else}
        <p class="px-3 py-3 text-[12px] text-fg-3">
          {loading ? "Loading the Log…" : "Nothing in the Log yet. Comments, questions, notes and findings show here as they land."}
        </p>
      {/each}
    </div>

    <div class="min-h-0 overflow-y-auto px-4 py-3" aria-label="Selected item">
      {#if selected}
        <div class="grid gap-2.5 max-w-[60rem]">
          <div class="flex items-center gap-1.5 min-w-0 text-[11.5px] text-fg-3">
            <span class="text-[10.5px] font-semibold px-1.5 leading-[17px] rounded shrink-0 {KIND_TEXT[selected.kind]}">{ITEM_KIND_LABEL[selected.kind]}</span>
            {@render statusChip(selected.status)}
            <span class="mono truncate" title={selected.file}>{itemLocation(selected)}</span>
            {#if selected.commit}
              <span class="mono shrink-0" title={selected.commit}>@ {shortSha(selected.commit)}</span>
            {/if}
            <span class="ml-auto shrink-0">{selected.author}{#if selected.at} · <span title={selected.at}>{timeAgo(selected.at)}</span>{/if}</span>
          </div>
          {#if selected.title}
            <h3 class="m-0 text-[13.5px] font-semibold {isClosed(selected.status) ? 'text-fg-3' : 'text-fg'}">{selected.title}</h3>
          {/if}
          {#if selected.body_markdown}
            <MarkdownText text={selected.body_markdown} className="text-[12.5px] text-fg-2" />
          {/if}

          <div class="grid gap-1">
            <span class="text-[11px] font-medium uppercase tracking-wide text-muted">Code at the time</span>
            {#if selected.code_at_the_time.length > 0}
              <pre class="m-0 px-2 py-1.5 rounded-md border border-hairline bg-card mono text-[11.5px] leading-[17px] overflow-x-auto" data-testid="log-code">{#each selected.code_at_the_time as line, i (i)}<div class={line.own ? "text-fg" : "text-fg-3"}>{line.text || " "}</div>{/each}</pre>
            {:else}
              <p class="m-0 text-[12px] text-fg-3">{NO_SAVED_CODE}</p>
            {/if}
          </div>

          <div class="grid gap-1">
            <span class="text-[11px] font-medium uppercase tracking-wide text-muted">Since then</span>
            {#each selected.events as event, i (event.id ?? `${event.kind}-${i}`)}
              <div class="grid gap-0.5 py-1 border-t border-hairline first-of-type:border-t-0" data-event={event.kind}>
                <span class="flex items-center gap-1.5 text-[11.5px] text-fg-3">
                  <span class="text-fg-2 shrink-0" title={event.commit ?? undefined}>{eventLabel(event)}</span>
                  {#if event.kind === "linked_commit" && commitSubject(log, event.commit)}
                    <span class="truncate text-fg-3">{commitSubject(log, event.commit)}</span>
                  {/if}
                  {#if event.at}<span class="ml-auto shrink-0" title={event.at}>{timeAgo(event.at)}</span>{/if}
                </span>
                {#if event.body_markdown}
                  <MarkdownText text={event.body_markdown} className="text-[12.5px] text-fg-2" />
                {/if}
              </div>
            {:else}
              <p class="m-0 text-[12px] text-fg-3">Nothing since.</p>
            {/each}
          </div>
        </div>
      {:else if !loading}
        <p class="m-0 text-[12px] text-fg-3">Select an item to see its code at the time and what happened since.</p>
      {/if}
    </div>
  </div>
</section>
