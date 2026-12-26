<script lang="ts">
  import { pageView } from "$lib/stores/pageView.svelte";
  import { rightRail } from "$lib/stores/rightRail.svelte";
  import { rightPanelTab, type RightPanelTab } from "$lib/stores/rightPanelTab.svelte";
  import { showOverviewSection, type OverviewSection } from "$lib/components/overview/overviewNav";
  import { isSecondaryTab, type SecondaryRightPanelTab } from "$lib/rightPanelTabs";
  import { rightPanelIdentity } from "$lib/viewIdentity";
  import RightPanel from "$lib/components/RightPanel.svelte";
  import CollapsedRightRail from "$lib/components/CollapsedRightRail.svelte";

  const RIGHT_PANEL_MIN = 280;
  const RIGHT_PANEL_MAX_FRAC = 0.6;
  const RIGHT_PANEL_DEFAULT = 340;
  const RIGHT_PANEL_STORAGE_KEY = "rightPanelWidth";

  const OVERVIEW_HOME: Record<SecondaryRightPanelTab, OverviewSection> = {
    branch: "branch",
    triage: "triage",
  };

  function clampRightPanelWidth(w: number): number {
    const max = Math.max(RIGHT_PANEL_MIN, window.innerWidth * RIGHT_PANEL_MAX_FRAC);
    return Math.min(max, Math.max(RIGHT_PANEL_MIN, w));
  }

  function recalledWidth(): number {
    try {
      const raw = Number(localStorage.getItem(RIGHT_PANEL_STORAGE_KEY) ?? NaN);
      return Number.isFinite(raw) ? clampRightPanelWidth(raw) : RIGHT_PANEL_DEFAULT;
    } catch {
      return RIGHT_PANEL_DEFAULT;
    }
  }

  function remember(width: number): boolean {
    try {
      localStorage.setItem(RIGHT_PANEL_STORAGE_KEY, String(width));
      return true;
    } catch {
      return false;
    }
  }

  let rightPanelWidth = $state(recalledWidth());
  let resizingRightPanel = $state(false);

  function expandRightPanelToTab(tab: RightPanelTab) {
    if (isSecondaryTab(tab)) {
      void showOverviewSection(OVERVIEW_HOME[tab]);
      return;
    }
    rightRail.expand();
    rightPanelTab.set(tab);
  }

  function onRightPanelResizeStart(e: MouseEvent) {
    e.preventDefault();
    resizingRightPanel = true;
    const startX = e.clientX;
    const startW = rightPanelWidth;

    const onMove = (ev: MouseEvent) => {
      rightPanelWidth = clampRightPanelWidth(startW + (startX - ev.clientX));
    };
    const onUp = () => {
      resizingRightPanel = false;
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      remember(rightPanelWidth);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  }
</script>

{#key pageView.current ? rightPanelIdentity(pageView.current) : "none"}
  {#if rightRail.collapsed}
    <CollapsedRightRail ai={pageView.current?.ai ?? null} onExpand={expandRightPanelToTab} />
  {:else}
    <RightPanel
      ai={pageView.current?.ai ?? null}
      width={rightPanelWidth}
      dragging={resizingRightPanel}
      onResizeStart={onRightPanelResizeStart}
      onCollapseToggle={rightRail.toggle}
    />
  {/if}
{/key}
