<script lang="ts">
  import Pill from "$lib/components/ui/Pill.svelte";
  import type { ArchEdge } from "$lib/protocol/generated/ArchEdge";
  import type { ArchMap } from "$lib/protocol/generated/ArchMap";
  import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
  import type { MapChange, RuleChange } from "./archChange";
  import { select, selectEdge, type Patch } from "./archState";
  import { folderOf, ruleText } from "./archStrip";
  import { BUTTON, HEADING, LINK, TONE_HEADING } from "./archStyle";
  import { callText, nameOf, reviewTold } from "./archText";

  interface Props {
    map: ArchMap;
    change: MapChange;
    overlay: ArchOverlay | null;
    onchange: (patch: Patch) => void;
    onopenpr: (pr: number) => void;
  }
  const { map, change, overlay, onchange, onopenpr }: Props = $props();

  const short = (sha: string | null) => (sha ? sha.slice(0, 7) : "");
  const title = $derived(change.pr === null ? null : (map.prs.find((held) => held.number === change.pr)?.title ?? null));
  const told = $derived(overlay ? reviewTold(overlay, map) : null);
  const rulesText = (count: number) => (count === 1 ? "1 rule" : `${count} rules`);
  const edgeTarget = (edge: Pick<ArchEdge, "from" | "to">) => selectEdge({ from: edge.from, to: edge.to });

  function fixText(held: RuleChange): string {
    const from = nameOf(held.edge.from, map);
    const to = nameOf(held.edge.to, map);
    if (held.rule === "bypass") return `${from} no longer calls ${to} around ${held.port ? nameOf(held.port, map) : "its port"}.`;
    return `${from} no longer calls up to ${to}.`;
  }

  const checks = $derived([
    ...change.points.map((held) => ({
      key: `p${held.edge.from}>${held.edge.to}`,
      text: `${ruleText(held, map)}. The layers are inferred, so it breaks no rule.`,
      target: edgeTarget(held.edge),
    })),
    ...change.sideways.map((edge) => ({
      key: `s${edge.from}>${edge.to}`,
      text: `${callText(edge, map)} is a new call inside one layer.`,
      target: edgeTarget(edge),
    })),
    ...change.unreferenced.map((finding, index) => ({
      key: `u${index}`,
      text: `Nothing reaches ${folderOf(finding.paths)} ${change.lens === "pr" ? "after this PR" : "any more"}.`,
      target: finding.parts.length > 0 ? select(finding.parts[0]) : null,
    })),
  ]);
</script>

{#snippet show(target: Patch | null)}
  {#if target}<button type="button" class={LINK} onclick={() => onchange(target)} data-testid="arch-change-show">Show on the map</button>{/if}
{/snippet}

<div class="flex flex-col gap-3.5" data-testid="arch-change-panel" data-lens={change.lens}>
  {#if change.lens === "pr"}
    <div class="flex flex-col gap-1">
      <span><Pill sans>This tab's PR</Pill></span>
      <h2 class="m-0 mt-1 text-[16px] font-semibold text-fg">{change.ref}</h2>
      {#if title}<span class="text-[12px] text-fg-3">{title}</span>{/if}
      {#if change.head && change.base}
        <span class="font-mono text-[12px] text-fg-3" data-testid="arch-change-commits">head {short(change.head)} against base {short(change.base)}</span>
      {/if}
    </div>
  {:else}
    <div class="flex flex-col gap-1">
      <h2 class="m-0 text-[16px] font-semibold text-fg">Main against {change.ref}</h2>
      <span class="font-mono text-[12px] text-fg-3" data-testid="arch-change-commits">main {short(change.head)}, {change.ref} {short(change.base)}</span>
    </div>
    <p class="m-0 text-[12.5px] text-fg-3">Green parts and calls are new on main. Dashed grey ones are gone. Amber parts moved layer.</p>
  {/if}

  {#if change.breaks.length > 0}
    <div>
      <h3 class={TONE_HEADING.error} data-testid="arch-change-heading-breaks">{change.lens === "pr" ? `Breaks ${rulesText(change.breaks.length)}` : "New rule breaks"}</h3>
      <div class="flex flex-col gap-2">
        {#each change.breaks as held (`${held.edge.from}>${held.edge.to}`)}
          <div class="flex flex-col gap-0.5 border-l-2 border-error py-0.5 pl-2.5 text-[12.5px]" data-testid="arch-change-break">
            <span class="font-semibold text-fg">{held.rule === "bypass" ? "Skips a declared port" : "Goes up a layer"}</span>
            <span class="text-fg-2">{ruleText(held, map)}.</span>
            {@render show(edgeTarget(held.edge))}
          </div>
        {/each}
      </div>
    </div>
  {/if}

  {#if change.fixes.length > 0}
    <div>
      <h3 class={TONE_HEADING.success} data-testid="arch-change-heading-fixes">Fixes {change.fixes.length}</h3>
      <div class="flex flex-col gap-2">
        {#each change.fixes as held (`${held.edge.from}>${held.edge.to}`)}
          <div class="flex flex-col gap-0.5 border-l-2 border-success py-0.5 pl-2.5 text-[12.5px]" data-testid="arch-change-fix">
            <span class="text-fg-2">{fixText(held)}</span>
            {@render show(edgeTarget(held.edge))}
          </div>
        {/each}
      </div>
    </div>
  {/if}

  {#if change.moves.length > 0}
    <div>
      <h3 class={HEADING}>Moved layer</h3>
      <div class="flex flex-col gap-2">
        {#each change.moves as move (move.part)}
          <div class="flex flex-col gap-0.5 border-l-2 border-warning py-0.5 pl-2.5 text-[12.5px]">
            <span class="text-fg-2">{nameOf(move.part, map)}: {move.from} to {move.to}.</span>
            {@render show(select(move.part))}
          </div>
        {/each}
      </div>
    </div>
  {/if}

  {#if checks.length > 0}
    <div>
      <h3 class={TONE_HEADING.warning} data-testid="arch-change-heading-checks">Check first</h3>
      <div class="flex flex-col gap-2">
        {#each checks as check (check.key)}
          <div class="flex flex-col gap-0.5 border-l-2 border-warning py-0.5 pl-2.5 text-[12.5px]" data-testid="arch-change-check">
            <span class="text-fg-2">{check.text}</span>
            {@render show(check.target)}
          </div>
        {/each}
      </div>
    </div>
  {/if}

  {#if change.lens === "pr" && change.breaks.length === 0 && change.fixes.length === 0 && checks.length === 0}
    <p class="m-0 text-[12.5px] text-fg-3">It breaks no rule and leaves nothing unreferenced.</p>
  {/if}

  {#if change.lens === "pr" && change.pr !== null}
    {@const pr = change.pr}
    <div class="-mx-4 h-px bg-line"></div>
    <div class="flex flex-col gap-1">
      <h3 class={HEADING}>What its review is told</h3>
      <p class="m-0 text-[12.5px] text-fg-3" data-testid="arch-review-gets">{told ?? `${change.ref} changes no part, so its review reads no part's doc.`}</p>
    </div>
    <div class="flex flex-wrap gap-1.5">
      <button type="button" class={BUTTON} onclick={() => onopenpr(pr)} data-testid="arch-open-pr">Open {change.ref}</button>
    </div>
  {/if}
</div>
