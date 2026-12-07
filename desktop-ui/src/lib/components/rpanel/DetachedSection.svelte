<script lang="ts">
  import type { Ai } from "$lib/pageTypes";
  import { app } from "$lib/stores/app.svelte";
  import { baseName } from "$lib/shortFileName";
  import { dismissArgs } from "$lib/dispositions";
  import type { Disposition } from "$lib/protocol/generated/Disposition";
  import DispositionMenu from "$lib/components/DispositionMenu.svelte";
  import { clip } from "./findingsPanel";
  import { KIND_LABEL } from "./commentsPanel";
  import { DETACHED_HEADING, detachedRows, type DetachedAction, type DetachedRow, type DetachedTab } from "./detachedSection";

  interface Props {
    ai: Ai | null;
    tab: DetachedTab;
  }

  const { ai, tab }: Props = $props();

  const rows = $derived(detachedRows(ai, tab));

  const KIND_TEXT: Record<DetachedRow["kind"], string> = {
    finding: "text-ai bg-ai/14",
    comment: "text-comment bg-comment/14",
    question: "text-question bg-question/14",
    note: "text-note bg-note/14",
  };

  function kindLabel(row: DetachedRow): string {
    return row.kind === "finding" ? "Finding" : KIND_LABEL[row.kind];
  }

  function run(action: DetachedAction) {
    if (action.id === "dismiss") return;
    void app.cmd(action.command, action.args);
  }

  function dismiss(id: string, disposition: Disposition, reason: string) {
    void app.cmd("dismiss_finding", dismissArgs(id, disposition, reason));
  }
</script>

{#if rows.length > 0}
  <section class="grid gap-1 rounded-lg border border-warning/40 bg-warning/6 px-2 py-1.5" aria-label="{DETACHED_HEADING} ({rows.length})">
    <span class="text-[12px] font-medium text-warning">{DETACHED_HEADING} ({rows.length})</span>
    {#each rows as row (row.id)}
      <div class="grid gap-[3px] py-1 border-t border-hairline first-of-type:border-t-0">
        <span class="flex items-center gap-1.5 min-w-0 text-[11px] text-fg-3">
          <span class="text-[10.5px] font-semibold px-1.5 leading-[17px] rounded shrink-0 {KIND_TEXT[row.kind]}">{kindLabel(row)}</span>
          <span class="mono truncate" title={row.file}>{clip(baseName(row.file), 20)}{row.originalLine === null ? "" : `:${row.originalLine}`}</span>
          <span class="ml-auto shrink-0 truncate">{row.reason}</span>
        </span>
        <span class="text-[12.5px] leading-snug text-fg">{row.title}</span>
        <span class="flex items-center gap-1 text-[11px]">
          {#each row.actions as action (action.id)}
            {#if action.id === "dismiss"}
              <DispositionMenu resolved={false} onanswer={(disposition, reason) => dismiss(row.id, disposition, reason)} />
            {:else}
              <button
                type="button"
                onclick={() => run(action)}
                class="px-2 h-6 rounded-[7px] text-fg-3 hover:bg-hover {action.id === 'delete' ? 'hover:text-del-fg' : 'hover:text-fg'}"
              >{action.label}</button>
            {/if}
          {/each}
        </span>
      </div>
    {/each}
  </section>
{/if}
