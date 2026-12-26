<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import MarkdownText from "$lib/components/ui/MarkdownText.svelte";
  import type { KnowledgeEdit } from "$lib/protocol/generated/KnowledgeEdit";
  import type { KnowledgePending } from "$lib/protocol/generated/KnowledgePending";
  import { lineDiff, pendingSource } from "./knowledgeModel";

  interface Props {
    item: KnowledgePending;
    current: string;
    busy: boolean;
    canStamp: boolean;
    onedit: (edit: KnowledgeEdit) => void;
  }
  const { item, current, busy, canStamp, onedit }: Props = $props();

  let editing = $state(false);
  let text = $state("");

  function startEditing() {
    text = item.body ?? "";
    editing = true;
  }

  const needsCheckout = $derived(item.kind !== "content" && !canStamp);
  const lines = $derived(item.kind === "content" ? lineDiff(current, item.body ?? "") : []);
  const heading = $derived.by(() => {
    if (item.kind === "verify") return "checked this doc against the code";
    return item.kind === "new_doc" ? "proposes a new doc" : "proposes new text";
  });
  const lineTone = { same: "text-fg-3", add: "bg-add-bg text-add-fg", del: "bg-del-bg text-del-fg" } as const;
  const lineMark = { same: " ", add: "+", del: "-" } as const;
</script>

<article class="flex flex-col gap-2 rounded-lg border border-line bg-card p-3 text-[13px]" data-testid="knowledge-pending-{item.id}">
  <p class="m-0 text-fg-2">{pendingSource(item)} {heading}{item.reason ? `: ${item.reason}` : "."}</p>
  {#if editing}
    <textarea class="w-full rounded-md border border-border bg-bg p-2 font-mono text-[12px] text-fg" rows="10" aria-label="Proposed text" bind:value={text}></textarea>
  {:else if item.kind === "content"}
    <pre class="m-0 max-h-80 overflow-auto rounded-md bg-bg p-2 font-mono text-[12px]" aria-label="Change to the doc">{#each lines as line, i (i)}<div class="whitespace-pre-wrap break-words {lineTone[line.kind]}">{lineMark[line.kind]} {line.text}</div>{/each}</pre>
  {:else if item.kind === "new_doc"}
    <MarkdownText text={item.body ?? ""} className="text-fg-2" />
  {/if}
  <div class="flex flex-wrap gap-1.5">
    {#if editing}
      <Button variant="primary" disabled={busy || needsCheckout} onclick={() => onedit({ kind: "keep_edited", pendingId: item.id, body: text })}>Keep my version</Button>
      <Button onclick={() => (editing = false)}>Cancel</Button>
    {:else}
      <Button variant="primary" disabled={busy || needsCheckout} onclick={() => onedit({ kind: "keep", pendingId: item.id })}>Keep</Button>
      {#if item.kind !== "verify"}<Button disabled={busy} onclick={startEditing}>Edit first</Button>{/if}
      <Button disabled={busy} onclick={() => onedit({ kind: "reject", pendingId: item.id })}>Reject</Button>
    {/if}
  </div>
</article>
