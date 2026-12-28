<script lang="ts">
  import type { MemoryProposalAction } from "$lib/protocol/generated/MemoryProposalAction";
  import type { RepoFindingRow } from "$lib/protocol/generated/RepoFindingRow";
  import type { OverviewView } from "$lib/repoHome/overviewModel";
  import AnalyticsCard from "./AnalyticsCard.svelte";
  import ChangesCard from "./ChangesCard.svelte";
  import FindingsCard from "./FindingsCard.svelte";
  import KnowledgeCard from "./KnowledgeCard.svelte";
  import MemoryCard from "./MemoryCard.svelte";
  import PrsCard from "./PrsCard.svelte";
  import RunsCard from "./RunsCard.svelte";

  export interface OverviewLinks {
    knowledge: (doc?: string) => string;
    memory: string;
    analytics: string;
    activity: string;
    setup: string;
  }

  interface Props {
    view: OverviewView | null;
    links: OverviewLinks;
    onrefresh: (docId: string) => Promise<void>;
    ondecide: (action: MemoryProposalAction) => Promise<void>;
    onopenfinding: (row: RepoFindingRow) => Promise<void>;
    onopenpr: (number: number) => Promise<void>;
  }
  const { view, links, onrefresh, ondecide, onopenfinding, onopenpr }: Props = $props();

  let busy = $state(false);
  let error = $state<string | null>(null);

  async function run(work: () => Promise<void>): Promise<boolean> {
    if (busy) return false;
    busy = true;
    error = null;
    try {
      await work();
      return true;
    } catch (e) {
      error = e && typeof e === "object" && "message" in e ? String(e.message) : String(e);
      return false;
    } finally {
      busy = false;
    }
  }
</script>

<div class="min-h-0 flex-1 overflow-auto p-6" role="tabpanel" aria-label="Overview" data-testid="repo-home-panel-overview">
  {#if error}
    <p class="m-0 mb-3 text-[12.5px] text-risk-high" role="alert">{error}</p>
  {/if}
  {#if view}
    <div class="grid grid-cols-1 content-start gap-5 lg:grid-cols-2">
      <KnowledgeCard
        view={view.knowledge}
        local={view.local}
        neverSetUp={view.neverSetUp}
        {busy}
        href={links.knowledge}
        setupHref={links.setup}
        onrefresh={(docId) => void run(() => onrefresh(docId))}
      />
      <MemoryCard view={view.memory} {busy} href={links.memory} ondecide={(action) => run(() => ondecide(action))} />
      <AnalyticsCard view={view.analytics} href={links.analytics} />
      <ChangesCard lines={view.changes} href={links.activity} />
      <FindingsCard view={view.findings} {busy} onopen={(row) => void run(() => onopenfinding(row))} />
      <RunsCard runs={view.runs} />
      <PrsCard view={view.prs} {busy} onopen={(number) => void run(() => onopenpr(number))} />
    </div>
  {/if}
</div>
