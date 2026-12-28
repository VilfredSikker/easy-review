<script lang="ts">
  import Pill from "$lib/components/ui/Pill.svelte";
  import type { ArchMap } from "$lib/protocol/generated/ArchMap";
  import type { MapChange } from "./archChange";
  import { callsOf } from "./archFocus";
  import type { CallModel } from "./archLayout";
  import { CLEAR, selectEdge, type Patch, type Trace } from "./archState";
  import { BUTTON, BUTTON_ON, FINDING_BORDER, HEADING, LINK, PATHS, ROW } from "./archStyle";
  import { canOpen } from "./archInside";
  import { folderOf } from "./archStrip";
  import { DOC_PILL, docState, filesText, findingLook, findingText, nameOf, partsText, pathList, referencesText, stampText, UPWARD } from "./archText";

  interface Props {
    id: string;
    map: ArchMap;
    calls: readonly CallModel[];
    change: MapChange | null;
    trace: Trace | null;
    docHref: (id: string) => string;
    draftHref: string;
    onchange: (patch: Patch) => void;
    onopenpr?: (pr: number, file?: string) => void;
    onopen?: ((part: string) => void) | null;
    inside?: boolean;
    within?: (from: string, to: string) => boolean;
  }
  const {
    id,
    map,
    calls,
    change,
    trace,
    docHref,
    draftHref,
    onchange,
    onopenpr = () => {},
    onopen = null,
    inside = false,
    within = () => false,
  }: Props = $props();

  const part = $derived(map.parts.find((held) => held.id === id) ?? change?.extraParts.find((held) => held.id === id) ?? null);
  const byKey = $derived(new Map(calls.map((call) => [call.key, call])));
  const out = $derived(callsOf(calls, id, "out"));
  const into = $derived(callsOf(calls, id, "in"));
  const findings = $derived(map.findings.filter((finding) => finding.parts.includes(id) || finding.edge?.from === id || finding.edge?.to === id));
  const mark = $derived(change?.marks.get(id) ?? null);
  const files = $derived(change?.files.get(id) ?? null);
  const leaves = $derived(change?.unreferenced.filter((finding) => finding.parts.includes(id)) ?? []);
  const moved = $derived(change?.moves.find((move) => move.part === id) ?? null);
  const owners = $derived(part ? [] : [...new Set(map.ports.filter((held) => held.system === id).map((held) => held.part))]);

  function pick(key: string) {
    const call = byKey.get(key);
    if (call) onchange(selectEdge({ from: call.from, to: call.to }));
  }

  const joiner = (index: number) => {
    if (index === 0) return "";
    return index === owners.length - 1 ? " and " : ", ";
  };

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
          {#if call?.bypass}<Pill sans tone="risk-high">skips {call.port ? nameOf(call.port, map) : "its port"}</Pill>{/if}
          {#if call?.upward}<Pill sans tone={UPWARD[call.upward].tone}>{UPWARD[call.upward].tag}</Pill>{/if}
          {#if call?.added}<Pill sans tone="success">new</Pill>{/if}
          {#if call?.gone}<Pill sans>removed</Pill>{/if}
          <span class="ml-auto font-mono text-[11.5px] text-muted" title={referencesText(row.references)}>{row.references}</span>
        </button>
      {/each}
    </div>
  {/if}
{/snippet}

<div class="flex flex-col gap-3.5" data-testid="arch-part-panel" data-part={id}>
  <div class="flex items-start gap-2">
    <div class="flex min-w-0 flex-col gap-1.5">
      <span><Pill sans>{part ? part.layer || "Unlayered" : "Outside system"}</Pill></span>
      <h2 class="m-0 truncate text-[16px] font-semibold text-fg">{nameOf(id, map)}</h2>
      {#if part}
        <span class="text-[12px] text-fg-3" data-testid="arch-panel-meta">
          {filesText(part.files)}{#if part.label && part.label !== part.id}, id <span class="font-mono">{part.id}</span>{/if}
        </span>
      {/if}
    </div>
    <button type="button" class="ml-auto p-0.5 text-[15px] leading-none text-muted hover:text-fg" aria-label="Close" onclick={() => onchange(CLEAR)}>✕</button>
  </div>

  {#if owners.length > 0}
    <p class="m-0 text-[12.5px] text-fg-3" data-testid="arch-panel-port">
      {owners.length === 1 ? "Declared port" : "Declared ports"}:
      {#each owners as owner, index (owner)}{joiner(index)}<span class="font-semibold text-fg" data-testid="arch-panel-port-owner"
          >{nameOf(owner, map)}</span
        >{/each}. Calls from anywhere else skip {owners.length === 1 ? "it" : "them"}.
    </p>
  {/if}

  {#if change && mark === "new"}
    <div class="flex flex-col gap-0.5 border-l-2 border-success py-0.5 pl-2.5 text-[12.5px]" data-testid="arch-panel-change" data-mark="new">
      <span class="font-semibold text-fg">{change.lens === "pr" ? `New in ${change.ref}` : `New since ${change.ref}`}</span>
      {#if part && change.lens === "pr"}
        <span class="text-fg-2">{filesText(part.files)}{part.paths[0] ? ` under ${part.paths[0]}` : ""}. Its review reads no doc for it yet.</span>
      {/if}
    </div>
  {:else if change && mark === "gone"}
    <div class="flex flex-col gap-0.5 border-l-2 border-muted py-0.5 pl-2.5 text-[12.5px]" data-testid="arch-panel-change" data-mark="gone">
      <span class="font-semibold text-fg">{change.lens === "pr" ? `Removed in ${change.ref}` : `Gone since ${change.ref}`}</span>
      {#if part}<span class="text-fg-2">It was in {part.layer || "no layer"}{part.paths[0] ? `, under ${part.paths[0]}` : ""}.</span>{/if}
    </div>
  {:else if change && mark === "changed"}
    <div class="flex flex-col gap-0.5 border-l-2 border-emphasis py-0.5 pl-2.5 text-[12.5px]" data-testid="arch-panel-change" data-mark="changed">
      <span class="font-semibold text-fg">Changed in {change.ref}</span>
      <span class="text-fg-2">{files ? `${filesText(files.files)} changed.` : "Its review reads this part's doc."}</span>
      {#each leaves as finding, index (index)}
        <span class="text-warning">Leaves {folderOf(finding.paths)} unreferenced ({filesText(finding.paths.length)}).</span>
      {/each}
      {#if change.pr !== null}
        {@const pr = change.pr}
        <button type="button" class={LINK} onclick={() => onopenpr(pr, files?.paths[0])} data-testid="arch-panel-open-diff">Open these files in the PR's diff</button>
      {/if}
    </div>
  {:else if change && mark === "moved" && moved}
    <div class="flex flex-col gap-0.5 border-l-2 border-warning py-0.5 pl-2.5 text-[12.5px]" data-testid="arch-panel-change" data-mark="moved">
      <span class="font-semibold text-fg">Moved layer</span>
      <span class="text-fg-2">From {moved.from} to {moved.to} since {change.ref}.</span>
    </div>
  {:else if change && mark === "importing"}
    <div class="flex flex-col gap-0.5 border-l-2 border-info py-0.5 pl-2.5 text-[12.5px]" data-testid="arch-panel-change" data-mark="importing">
      <span class="font-semibold text-fg">Imports a part {change.ref} changes</span>
      <span class="text-fg-2">Its review is told this part may feel the change.</span>
    </div>
  {/if}

  <div class="flex flex-wrap gap-1.5">
    {#if onopen && part && canOpen(part)}
      <button type="button" class={BUTTON} onclick={() => onopen(id)} data-testid="arch-panel-open">Open {nameOf(id, map)} ›</button>
    {/if}
    <button type="button" class={traceButton("down")} aria-pressed={trace === "down"} onclick={() => onchange({ trace: trace === "down" ? null : "down" })}
      >What it reaches</button
    >
    <button type="button" class={traceButton("up")} aria-pressed={trace === "up"} onclick={() => onchange({ trace: trace === "up" ? null : "up" })}
      >What reaches it</button
    >
  </div>

  {#if part}
    {#if part.paths.length > 0}
      <div>
        <h3 class={HEADING}>Paths</h3>
        <div class="flex flex-col {PATHS}" data-testid="arch-panel-paths">
          {#each part.paths as path (path)}<span class="truncate" title={path}>{path}</span>{/each}
        </div>
      </div>
    {/if}

    {#if !inside}
    <div>
      <h3 class={HEADING}>Knowledge doc</h3>
      {#if part.docId}
        {@const doc = DOC_PILL[docState(part.docId, part.docFreshness)]}
        <a class="{ROW} -mx-1.5 flex-col gap-0.5 no-underline" href={docHref(part.docId)} data-testid="arch-panel-doc">
          <span class="flex w-full min-w-0 items-baseline gap-2">
            <span class="min-w-0 truncate" title={part.docId} data-testid="arch-panel-doc-id">{part.docId}</span>
            <span class="shrink-0" data-testid="arch-panel-doc-state"><Pill sans tone={doc.tone}>{doc.text}</Pill></span>
          </span>
          {#if part.docCommitsSince !== null}
            <span class="text-[11.5px] text-muted" data-testid="arch-panel-stamp">{stampText(part.docCommitsSince)}</span>
          {/if}
        </a>
      {:else}
        <p class="m-0 text-[12.5px] text-fg-3">
          No doc covers this part. <a class="text-fg-3 underline decoration-border underline-offset-2 hover:text-fg" href={draftHref} data-testid="arch-panel-draft"
            >Draft one</a
          >
        </p>
      {/if}
    </div>
    {/if}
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
          {@const paths = pathList(finding.paths)}
          {@const look = findingLook(finding)}
          <div class="flex flex-col gap-0.5 border-l-2 py-0.5 pl-2.5 text-[12.5px] {FINDING_BORDER[look.tone]}" data-testid="arch-panel-finding">
            <span class="font-semibold {look.strong}">{look.title}</span>
            <span class="text-fg-2">{findingText(finding, map, finding.edge ? within(finding.edge.from, finding.edge.to) : false)}</span>
            {#if paths.shown.length > 0}
              <span class="flex flex-col {PATHS}" data-testid="arch-finding-paths">
                {#each paths.shown as path (path)}<span class="truncate" title={path}>{path}</span>{/each}
                {#if paths.more > 0}<span>and {paths.more} more</span>{/if}
              </span>
            {/if}
          </div>
        {/each}
      </div>
    </div>
  {/if}
</div>
