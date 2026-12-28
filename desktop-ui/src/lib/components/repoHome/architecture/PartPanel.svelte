<script lang="ts">
  import Pill from "$lib/components/ui/Pill.svelte";
  import type { ArchMap } from "$lib/protocol/generated/ArchMap";
  import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
  import { callsOf } from "./archFocus";
  import type { CallModel } from "./archLayout";
  import { CLEAR, selectEdge, type Patch, type Trace } from "./archState";
  import { BUTTON, BUTTON_ON, FINDING_BORDER, HEADING, ROW } from "./archStyle";
  import { FINDING_TONE, FRESHNESS_PILL, filesText, findingTitle, nameOf, partsText, referencesText } from "./archText";

  interface Props {
    id: string;
    map: ArchMap;
    calls: readonly CallModel[];
    overlay: ArchOverlay | null;
    trace: Trace | null;
    docHref: (id: string) => string;
    onchange: (patch: Patch) => void;
  }
  const { id, map, calls, overlay, trace, docHref, onchange }: Props = $props();

  const part = $derived(map.parts.find((held) => held.id === id) ?? null);
  const byKey = $derived(new Map(calls.map((call) => [call.key, call])));
  const out = $derived(callsOf(calls, id, "out"));
  const into = $derived(callsOf(calls, id, "in"));
  const findings = $derived(map.findings.filter((finding) => finding.parts.includes(id)));
  const changed = $derived(overlay?.touched.includes(id) ?? false);
  const importing = $derived(!changed && (overlay?.importing.includes(id) ?? false));

  function pick(key: string) {
    const call = byKey.get(key);
    if (call) onchange(selectEdge({ from: call.from, to: call.to }));
  }

  const traceButton = (way: Trace) => (trace === way ? BUTTON_ON : BUTTON);
</script>

{#snippet rows(list: ReturnType<typeof callsOf>, empty: string)}
  {#if list.length === 0}
    <p class="m-0 text-[12.5px] text-fg-3">{empty}</p>
  {:else}
    <div class="-mx-1.5 flex flex-col">
      {#each list as row (row.key)}
        {@const call = byKey.get(row.key)}
        <button type="button" class={ROW} onclick={() => pick(row.key)} data-testid="arch-panel-call">
          <span class="truncate">{nameOf(row.id, map)}</span>
          {#if call?.bypass}<Pill tone="risk-high">skips {call.port ? nameOf(call.port, map) : "its port"}</Pill>{/if}
          {#if call?.added}<Pill tone="success">new</Pill>{/if}
          <span class="ml-auto font-mono text-[11.5px] text-muted" title={referencesText(row.references)}>{row.references}</span>
        </button>
      {/each}
    </div>
  {/if}
{/snippet}

<div class="flex flex-col gap-3.5" data-testid="arch-part-panel" data-part={id}>
  <div class="flex items-start gap-2">
    <div class="flex min-w-0 flex-col gap-1.5">
      <span><Pill>{part ? part.layer || "Unlayered" : "Outside system"}</Pill></span>
      <h2 class="m-0 truncate text-[16px] font-semibold text-fg">{nameOf(id, map)}</h2>
      {#if part}
        <span class="text-[12px] text-fg-3">
          {filesText(part.files)}{#if part.label && part.label !== part.id}, id <span class="font-mono">{part.id}</span>{/if}
        </span>
      {/if}
    </div>
    <button type="button" class="ml-auto p-0.5 text-[15px] leading-none text-muted hover:text-fg" aria-label="Close" onclick={() => onchange(CLEAR)}>✕</button>
  </div>

  {#if overlay && changed}
    <div class="flex flex-col gap-0.5 border-l-2 border-emphasis py-0.5 pl-2.5 text-[12.5px]">
      <span class="font-semibold text-fg">Changed in PR #{overlay.pr}</span>
      <span class="text-fg-2">Its review reads this part's doc.</span>
    </div>
  {:else if overlay && importing}
    <div class="flex flex-col gap-0.5 border-l-2 border-info py-0.5 pl-2.5 text-[12.5px]">
      <span class="font-semibold text-fg">Imports a part PR #{overlay.pr} changes</span>
      <span class="text-fg-2">Its review is told this part may feel the change.</span>
    </div>
  {/if}

  <div class="flex flex-wrap gap-1.5">
    <button type="button" class={traceButton("down")} aria-pressed={trace === "down"} onclick={() => onchange({ trace: trace === "down" ? null : "down" })}
      >What it reaches</button
    >
    <button type="button" class={traceButton("up")} aria-pressed={trace === "up"} onclick={() => onchange({ trace: trace === "up" ? null : "up" })}
      >What reaches it</button
    >
  </div>

  {#if part}
    <div>
      <h3 class={HEADING}>Knowledge doc</h3>
      {#if part.docId}
        <a class="{ROW} -mx-1.5 no-underline" href={docHref(part.docId)} data-testid="arch-panel-doc">
          <span class="truncate">{part.docId}</span>
          {#if part.docFreshness}<Pill tone={FRESHNESS_PILL[part.docFreshness].tone}>{FRESHNESS_PILL[part.docFreshness].text}</Pill>{/if}
        </a>
      {:else}
        <p class="m-0 text-[12.5px] text-fg-3">No doc covers this part.</p>
      {/if}
    </div>
    <div>
      <h3 class={HEADING}>Calls {partsText(out.length)}</h3>
      {@render rows(out, "Nothing.")}
    </div>
  {/if}

  <div>
    <h3 class={HEADING}>Called by {partsText(into.length)}</h3>
    {@render rows(into, "Nothing in this map calls it.")}
  </div>

  {#if findings.length > 0}
    <div>
      <h3 class={HEADING}>Findings</h3>
      <div class="flex flex-col gap-2">
        {#each findings as finding, index (index)}
          <div class="flex flex-col gap-0.5 border-l-2 py-0.5 pl-2.5 text-[12.5px] {FINDING_BORDER[FINDING_TONE[finding.kind]]}">
            <span class="font-semibold {finding.kind === 'port_bypass' ? 'text-error' : 'text-fg'}">{findingTitle(finding.kind, finding.checkFirst)}</span>
            <span class="text-fg-2">{finding.summary}</span>
          </div>
        {/each}
      </div>
    </div>
  {/if}
</div>
