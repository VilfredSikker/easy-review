<script lang="ts">
  import Card from "$lib/components/ui/Card.svelte";
  import SectionLabel from "$lib/components/ui/SectionLabel.svelte";
  import { resources } from "$lib/stores/resourceStore";
  import { tabsResource } from "$lib/stores/tabsResource.svelte";
  import OverviewSection from "./OverviewSection.svelte";
  import { analyticsView } from "./overviewAnalytics";

  const TH = "px-2 py-1.5 text-left text-[10px] font-semibold uppercase tracking-[.05em] text-fg-3";
  const TH_NUM = `${TH} text-right`;
  const TD = "border-t border-hairline px-2 py-1.5 text-[12px] text-fg-2";
  const TD_NUM = `${TD} text-right font-mono`;
  const LABEL = "m-0 mb-1.5 text-[11px] font-medium uppercase tracking-[.06em] text-fg-3";
  const EMPTY = "border-t border-hairline px-2 py-1.5 text-[12px] text-fg-3";

  const remote = $derived(tabsResource.activeTab?.remote ?? null);
  const key = $derived(remote === null ? null : { kind: "analytics" as const, remote });
  const held = $derived(key === null ? undefined : resources.get(key)?.value);
  const analytics = $derived(held?.kind === "analytics" ? held : null);
  const view = $derived(analyticsView(analytics));

  $effect(() => {
    return key === null ? undefined : resources.show(key);
  });
</script>

{#if remote}
  <OverviewSection name="analytics" title="Review analytics" card class="mt-8">
    <Card>
      <div class="flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <SectionLabel>Review analytics</SectionLabel>
        <span class="mono text-[11px] text-fg-3">{remote}</span>
        {#if view}
          <span class="text-[11.5px] text-fg-3" data-testid="analytics-unreadable">
            {view.unreadable} unreadable bucket{view.unreadable === 1 ? "" : "s"}
          </span>
        {/if}
      </div>

      {#if view}
        <div class="mt-3 grid gap-4 md:grid-cols-2">
          <div>
            <p class={LABEL}>Reviews by flow</p>
            <table class="w-full border-collapse">
              <thead>
                <tr>
                  <th class={TH} scope="col">Depth</th>
                  <th class={TH} scope="col">Flow</th>
                  <th class={TH_NUM} scope="col">Reviews</th>
                </tr>
              </thead>
              <tbody>
                {#each view.flows as row (row.depth + row.kind)}
                  <tr>
                    <td class={TD}>{row.depth}</td>
                    <td class={TD}>{row.kind}</td>
                    <td class={TD_NUM}>{row.reviews}</td>
                  </tr>
                {:else}
                  <tr><td class={EMPTY} colspan="3">No completed reviews yet</td></tr>
                {/each}
              </tbody>
            </table>
          </div>

          <div>
            <p class={LABEL}>Findings</p>
            <table class="w-full border-collapse">
              <thead>
                <tr>
                  <th class={TH} scope="col">Decision</th>
                  <th class={TH_NUM} scope="col">Count</th>
                </tr>
              </thead>
              <tbody>
                {#each view.findings as row (row.label)}
                  <tr>
                    <td class={TD}>{row.label}</td>
                    <td class={TD_NUM}>{row.count}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>

          <div>
            <p class={LABEL}>Time to decide</p>
            <table class="w-full border-collapse">
              <thead>
                <tr>
                  <th class={TH} scope="col">Measure</th>
                  <th class={TH_NUM} scope="col">Value</th>
                </tr>
              </thead>
              <tbody>
                <tr>
                  <td class={TD}>Median</td>
                  <td class={TD_NUM}>{view.time.median}</td>
                </tr>
                <tr>
                  <td class={TD}>P90</td>
                  <td class={TD_NUM}>{view.time.p90}</td>
                </tr>
                <tr>
                  <td class={TD}>Timed findings</td>
                  <td class={TD_NUM}>{view.time.timed}</td>
                </tr>
                <tr>
                  <td class={TD}>Not timed</td>
                  <td class={TD_NUM}>{view.time.notTimed}</td>
                </tr>
              </tbody>
            </table>
          </div>

          <div>
            <p class={LABEL}>Top dismissed categories</p>
            <table class="w-full border-collapse">
              <thead>
                <tr>
                  <th class={TH} scope="col">Category</th>
                  <th class={TH_NUM} scope="col">Dismissed</th>
                  <th class={TH_NUM} scope="col">Decided</th>
                </tr>
              </thead>
              <tbody>
                {#each view.categories as row (row.category)}
                  <tr>
                    <td class={TD}>{row.category}</td>
                    <td class={TD_NUM}>{row.dismissed}</td>
                    <td class={TD_NUM}>{row.decided}</td>
                  </tr>
                {:else}
                  <tr><td class={EMPTY} colspan="3">No dismissed findings yet</td></tr>
                {/each}
              </tbody>
            </table>
          </div>
        </div>
      {:else}
        <p class="mt-2 text-[12.5px] text-fg-3">Loading review analytics…</p>
      {/if}
    </Card>
  </OverviewSection>
{/if}
