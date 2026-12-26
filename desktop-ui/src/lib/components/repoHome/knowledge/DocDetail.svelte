<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import MarkdownText from "$lib/components/ui/MarkdownText.svelte";
  import type { KnowledgeEdit } from "$lib/protocol/generated/KnowledgeEdit";
  import type { KnowledgePending } from "$lib/protocol/generated/KnowledgePending";
  import type { KnowledgeRow } from "$lib/protocol/generated/KnowledgeRow";
  import PendingItem from "./PendingItem.svelte";
  import {
    FRESHNESS_LABEL,
    FRESHNESS_TONE,
    changeText,
    needsAttention,
    pendingSource,
    routesText,
    shortCommit,
    writtenByLine,
  } from "./knowledgeModel";

  interface Props {
    doc: KnowledgeRow;
    pending: KnowledgePending[];
    busy: boolean;
    canStamp: boolean;
    onrefresh: () => void;
    onstartedit: () => void;
    onedit: (edit: KnowledgeEdit) => void;
  }
  const { doc, pending, busy, canStamp, onrefresh, onstartedit, onedit }: Props = $props();

  const flag = $derived(doc.lastFlag);
  const noCheckout = $derived(canStamp ? undefined : "Needs a local checkout of this repo");
  const changed = $derived(doc.mostChanged.map((file) => `${file.path} (${file.lines} lines)`));
  const flagFrom = $derived(
    flag
      ? pendingSource({
          pr: flag.pr,
          fromContributor: pending.some((item) => item.id === flag.pendingId && item.fromContributor),
        })
      : "",
  );
</script>

<div class="flex min-w-0 flex-col gap-3" data-testid="knowledge-detail">
  <div class="flex flex-wrap items-center justify-between gap-2">
    <h2 class="m-0 text-[15px] font-semibold text-fg">{doc.title}</h2>
    <div class="flex flex-wrap gap-1.5">
      <Button variant="primary" disabled={busy || !canStamp} title={noCheckout} onclick={onrefresh}>Refresh with an agent</Button>
      <Button disabled={busy} onclick={onstartedit}>Edit</Button>
      <Button disabled={busy || !canStamp} title={noCheckout} onclick={() => onedit({ kind: "mark_checked", id: doc.id })}>Mark as checked</Button>
    </div>
  </div>
  <p class="m-0 break-all font-mono text-[12px] text-fg-3">{routesText(doc.routes)}</p>

  {#if needsAttention(doc) || doc.freshness === "unknown" || flag}
    <div class="flex flex-col gap-1.5 rounded-lg border border-line bg-card px-3.5 py-3 text-[13px]" data-testid="knowledge-why">
      <span>
        <span class="font-medium {FRESHNESS_TONE[doc.freshness]}">{FRESHNESS_LABEL[doc.freshness]}</span>
        {#if changeText(doc)}<span class="text-fg-2"> · {changeText(doc)}{doc.commit && doc.freshness !== "unknown" ? ` since ${shortCommit(doc.commit)}` : ""}</span>{/if}
      </span>
      {#if changed.length > 0}<span class="break-all text-fg-3">Most change: {changed.join(", ")}</span>{/if}
      {#if doc.newFiles.length > 0}<span class="break-all text-fg-3">New: {doc.newFiles.join(", ")}</span>{/if}
      {#if flag}<span class="text-fg-3">{flagFrom} noted: {flag.reason}</span>{/if}
    </div>
  {/if}

  {#each pending as item (item.id)}
    <PendingItem {item} current={doc.body} {busy} {canStamp} {onedit} />
  {/each}

  <div class="border-t border-line pt-3 text-[13px] text-fg-2">
    <MarkdownText text={doc.body} />
  </div>
  <p class="m-0 text-[12px] text-muted">{writtenByLine(doc)}</p>
</div>
