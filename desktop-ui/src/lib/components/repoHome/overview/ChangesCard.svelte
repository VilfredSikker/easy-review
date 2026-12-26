<script lang="ts">
  import Pill from "$lib/components/ui/Pill.svelte";
  import type { ChangeLine } from "$lib/repoHome/overviewModel";
  import SectionCard from "./SectionCard.svelte";

  const { lines, href }: { lines: ChangeLine[] | null; href: string } = $props();
</script>

<SectionCard title="What agents changed here" name="changes" link={{ href, label: "All activity" }} wide>
  {#if !lines}
    <p class="m-0 text-[12.5px] text-fg-3">Loading activity…</p>
  {:else}
    <ul class="m-0 flex list-none flex-col gap-2 p-0 text-[13px]">
      {#each lines as line (line.id)}
        <li class="flex flex-wrap items-baseline gap-3">
          <span class="w-12 shrink-0 font-mono text-[12px] text-muted">{line.when}</span>
          <span class="min-w-0 flex-1 basis-72 text-fg-2">{line.text}</span>
          <Pill tone={line.tone}>{line.result}</Pill>
        </li>
      {:else}
        <li class="text-[12.5px] text-fg-3">No agent has changed anything yet.</li>
      {/each}
    </ul>
  {/if}
</SectionCard>
