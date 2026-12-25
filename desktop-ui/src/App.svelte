<script lang="ts">
  import { onMount } from "svelte";
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { resources } from "$lib/stores/resourceStore";
  import { tabsResource } from "$lib/stores/tabsResource.svelte";
  import "$lib/stores/diffResource.svelte";
  import "$lib/stores/reviewedResource.svelte";
  import "$lib/stores/prResource.svelte";
  import "$lib/stores/githubResource.svelte";
  import "$lib/stores/memoryResource.svelte";
  import "$lib/stores/selectionResource.svelte";
  import { arena } from "$lib/stores/arena.svelte";
  import { followRunProgress } from "$lib/stores/arenaResource.svelte";
  import { startNotices, stopNotices } from "$lib/stores/noticeFeed.svelte";
  import { initKeyboard } from "$lib/stores/keyboard";
  import { watchPageFocus } from "$lib/pageFocus";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import AppMark from "$lib/components/AppMark.svelte";
  import FileTree from "$lib/components/FileTree.svelte";
  import DiffView from "$lib/components/DiffView.svelte";
  import LeftSidebar from "$lib/components/LeftSidebar.svelte";
  import RightPanel from "$lib/components/RightPanel.svelte";
  import CollapsedRightRail from "$lib/components/CollapsedRightRail.svelte";
  import Toast from "$lib/components/Toast.svelte";
  import CommandPalette from "$lib/components/CommandPalette.svelte";
  import AiReviewFilesModal from "$lib/components/AiReviewFilesModal.svelte";
  import ProfessorFocusModal from "$lib/components/ProfessorFocusModal.svelte";
  import ArenaLauncher from "$lib/components/arena/ArenaLauncher.svelte";
  import ArenaRunningPanel from "$lib/components/arena/ArenaRunningPanel.svelte";
  import ArenaOverlay from "$lib/components/arena/ArenaOverlay.svelte";
  import EmptyState from "$lib/components/EmptyState.svelte";
  import PrUrlModal from "$lib/components/PrUrlModal.svelte";
  import RepoSetupModal from "$lib/components/RepoSetupModal.svelte";
  import TabStrip from "$lib/components/TabStrip.svelte";
  import TopBar from "$lib/components/shell/TopBar.svelte";
  import ViewBar from "$lib/components/shell/ViewBar.svelte";
  import StaleBanner from "$lib/components/shell/StaleBanner.svelte";
  import LocalBranchBanner from "$lib/components/shell/LocalBranchBanner.svelte";
  import ConfigLoadBanner from "$lib/components/shell/ConfigLoadBanner.svelte";
  import TourEmptyState from "$lib/components/TourEmptyState.svelte";
  import { isReviewMainView } from "$lib/stores/reviewPageModel";
  import { sidebarProjects, sidebarProjectsLoaded } from "$lib/sidebarReads";
  import { reviewPage } from "$lib/stores/reviewPage.svelte";
  import { refHighlight } from "$lib/stores/referenceHighlight.svelte";
  import OverviewView from "$lib/components/overview/OverviewView.svelte";
  import { showOverviewSection, type OverviewSection } from "$lib/components/overview/overviewNav";
  import { isSecondaryTab, type SecondaryRightPanelTab } from "$lib/rightPanelTabs";
  import Terminal from "$lib/components/Terminal.svelte";
  import { terminal } from "$lib/stores/terminal.svelte";
  import { rightRail } from "$lib/stores/rightRail.svelte";
  import { layoutPanels } from "$lib/stores/layoutPanels.svelte";
  import { rightPanelTab, type RightPanelTab } from "$lib/stores/rightPanelTab.svelte";
  import BrowserView from "$lib/components/BrowserView.svelte";
  import AgentOutputView from "$lib/components/AgentOutputView.svelte";
  import ExportReviewView from "$lib/components/ExportReviewView.svelte";
  import LogView from "$lib/components/LogView.svelte";
  import InboxView from "$lib/components/InboxView.svelte";
  import SettingsPage from "$lib/components/settings/SettingsPage.svelte";
  import { showFullWelcome as showFullWelcomeFor } from "$lib/welcomeVisibility";
  import { browser } from "$lib/stores/browser.svelte";
  import { resolveTabRoot } from "$lib/resolveTabRoot";
  import { installExternalLinkGuard } from "$lib/openExternalUrl";
  import { startWindowDrag } from "$lib/windowDrag";
  import { applyTheme } from "$lib/themes";
  import { sessionResource } from "$lib/stores/sessionResource.svelte";
  import { rightPanelIdentity } from "$lib/viewIdentity";
  import { hiddenLayerStyle, tourTreeStyle } from "$lib/reviewLayerStyle";
  import { createViewSwitchProfiler } from "$lib/viewSwitchProfile";

  // Follow the configured theme (`display.theme`, same as the TUI): override
  // the CSS vars on the root element and switch the Shiki syntax theme.
  $effect(() => {
    if (!pageView.current) return;
    const theme = applyTheme(sessionResource.theme);
    if (app.currentSyntaxTheme !== theme.syntaxThemeId) {
      app.currentSyntaxTheme = theme.syntaxThemeId;
    }
  });

  const hasOpenTabs = $derived(tabsResource.tabs.length > 0);
  /**
   * True when the loaded resources confirm there is no repo/diff and no saved
   * projects. They arrive in separate fetches, so an open tab or a project
   * list not yet fetched is not taken for an empty app.
   */
  const naturalEmpty = $derived(
    pageView.current !== null &&
      !hasOpenTabs &&
      sidebarProjectsLoaded() &&
      pageView.current.branch === "" &&
      pageView.current.files.length === 0 &&
      sidebarProjects(pageView.current).length === 0,
  );
  const explicitFullWelcome = $derived(app.showEmptyState && pageView.current !== null && !hasOpenTabs);
  const showFullWelcome = $derived(
    showFullWelcomeFor({
      naturalEmpty,
      explicitFullWelcome,
      loading: pageView.current === null,
      mainView: app.mainView,
    }),
  );
  const viewPending = $derived(pageView.current === null);
  /** "New review" while tabs are open — overlay on top of the review shell. */
  const showWelcomeOverlay = $derived(app.showEmptyState && hasOpenTabs && !naturalEmpty);

  let drawerHeight = $state(280);

  const RIGHT_PANEL_MIN = 280;
  const RIGHT_PANEL_MAX_FRAC = 0.6;
  const RIGHT_PANEL_DEFAULT = 340;
  const RIGHT_PANEL_STORAGE_KEY = "rightPanelWidth";

  let rightPanelWidth = $state(RIGHT_PANEL_DEFAULT);
  let resizingRightPanel = $state(false);

  // Branch & PR, Triage and Diagrams moved from the panel to the Overview; the
  // collapsed rail's shortcuts for them go there.
  const OVERVIEW_HOME: Record<SecondaryRightPanelTab, OverviewSection> = {
    branch: "branch",
    triage: "triage",
  };

  function expandRightPanelToTab(tab: RightPanelTab) {
    if (isSecondaryTab(tab)) {
      void showOverviewSection(OVERVIEW_HOME[tab]);
      return;
    }
    rightRail.expand();
    rightPanelTab.set(tab);
  }

  function clampRightPanelWidth(w: number): number {
    const max = Math.max(RIGHT_PANEL_MIN, window.innerWidth * RIGHT_PANEL_MAX_FRAC);
    return Math.min(max, Math.max(RIGHT_PANEL_MIN, w));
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
      try {
        localStorage.setItem(RIGHT_PANEL_STORAGE_KEY, String(rightPanelWidth));
      } catch {
        /* ignore */
      }
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  }

  // Drag the 4px handle along the drawer's top edge to resize. Height is
  // clamped to a sane range and persisted to localStorage on drag-end so it
  // survives app restarts.
  const DRAWER_MIN = 100;
  const DRAWER_STORAGE_KEY = "terminalDrawerHeight";

  function clampDrawerHeight(h: number): number {
    const max = Math.max(DRAWER_MIN, window.innerHeight * 0.85);
    return Math.min(max, Math.max(DRAWER_MIN, h));
  }

  let dragging = $state(false);
  let terminalRefitToken = $state(0);

  function onResizeStart(e: MouseEvent) {
    e.preventDefault();
    dragging = true;
    const startY = e.clientY;
    const startH = drawerHeight;

    const onMove = (ev: MouseEvent) => {
      drawerHeight = clampDrawerHeight(startH + (startY - ev.clientY));
    };
    const onUp = () => {
      dragging = false;
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      try {
        localStorage.setItem(DRAWER_STORAGE_KEY, String(drawerHeight));
      } catch {
        /* ignore */
      }
      terminalRefitToken += 1;
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  }

  const browserLayout = $derived(browser.layout);
  const isSettingsView = $derived(app.mainView === "settings");
  const showDiff = $derived(!isSettingsView && browserLayout !== "fullscreen");
  const showBrowser = $derived(
    !isSettingsView && (browserLayout === "split" || browserLayout === "fullscreen"),
  );

  $effect(() => {
    if (!showBrowser) browser.concealPane();
  });
  let browserSplitRatio = $state(0.45);
  let resizingBrowserSplit = $state(false);
  let splitDebounce: ReturnType<typeof setTimeout> | null = null;

  /** Diff column only shares width with the browser in split mode. */
  const browserSplitWithDiff = $derived(showBrowser && browserLayout === "split");
  const diffColumnFlex = $derived(
    browserSplitWithDiff ? `${browserSplitRatio} 1 0%` : "1 1 0%",
  );

  $effect(() => {
    if (resizingBrowserSplit) return;
    const r = browser.splitRatio;
    if (r == null || !Number.isFinite(r)) return;
    if (Math.abs(browserSplitRatio - r) < 0.001) return;
    browserSplitRatio = r;
  });

  function onBrowserSplitResizeStart(e: MouseEvent) {
    e.preventDefault();
    resizingBrowserSplit = true;
    const row = (e.currentTarget as HTMLElement).parentElement;
    if (!row) return;
    const rect = row.getBoundingClientRect();

    const onMove = (ev: MouseEvent) => {
      const frac = (ev.clientX - rect.left) / rect.width;
      browserSplitRatio = Math.min(0.65, Math.max(0.35, frac));
    };
    const onUp = () => {
      resizingBrowserSplit = false;
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      if (splitDebounce) clearTimeout(splitDebounce);
      splitDebounce = setTimeout(() => {
        void browser.setSplitRatio(browserSplitRatio);
      }, 150);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  }

  const isReviewView = $derived(isReviewMainView(app.mainView));
  const reviewLayers = $derived(reviewPage.layers);
  $effect(() => {
    if (app.mainView === "overview") reviewPage.noteOverviewShown();
  });
  // The usages popover is anchored in the diff and listens on `window`; left
  // open under a hidden diff it would keep claiming the arrows and Enter.
  $effect(() => {
    if (reviewLayers.diff !== "shown") refHighlight.closePopover();
  });
  const inTour = $derived(pageView.current?.mode === "tour");
  const viewMode = $derived(pageView.current?.mode ?? "");
  const viewSwitchProfiler = createViewSwitchProfiler();
  $effect(() => {
    viewSwitchProfiler.observe({ view: app.mainView, mode: viewMode });
  });
  /** Tour mode with no tour for this view draws an empty state, not a pillar-less diff. */
  const tourMissing = $derived(inTour && !(pageView.current?.tour?.available ?? false));
  /** The findings panel sits beside the Tour and the Diff, never over other pages. */
  const showRightPanel = $derived(showDiff && app.mainView === "diff");

  const activeTabIdx = $derived(tabsResource.active);
  const activeTab = $derived(tabsResource.tabs[activeTabIdx]);
  const activeTabRoot = $derived(resolveTabRoot(pageView.current, activeTab));

  $effect(() => {
    pageView.current;
    arena.syncFromSnapshot();
  });

  onMount(() => {
    // This shell draws the `overview` main view, so the Overview page and its
    // `1` key are live from here on.
    reviewPage.registerOverview();
    // Restore persisted drawer height before the drawer can render.
    try {
      const raw = localStorage.getItem(DRAWER_STORAGE_KEY);
      const parsed = raw ? Number(raw) : NaN;
      if (Number.isFinite(parsed)) drawerHeight = clampDrawerHeight(parsed);
    } catch {
      /* ignore */
    }
    try {
      const raw = localStorage.getItem(RIGHT_PANEL_STORAGE_KEY);
      const parsed = raw ? Number(raw) : NaN;
      if (Number.isFinite(parsed)) rightPanelWidth = clampRightPanelWidth(parsed);
    } catch {
      /* ignore */
    }
    void import("$lib/dev/log").then(({ initDevLog }) => initDevLog());
    const stopSwitchProfiler = viewSwitchProfiler.start();
    void resources.start();
    startNotices();
    const cleanupKeyboard = initKeyboard();
    const cleanupPageFocus = watchPageFocus(window, {
      browserShown: () => browser.layout !== "hidden",
      windowFocused: () => getCurrentWindow().isFocused(),
      dismiss: () => refHighlight.closePopover(),
    });
    const cleanupLinkGuard = installExternalLinkGuard();
    // A live run's progress reaches the arena page through `jobs`.
    const unlistenArena = followRunProgress(() => arena.onRevision());
    return () => {
      cleanupKeyboard();
      cleanupPageFocus();
      cleanupLinkGuard();
      stopSwitchProfiler();
      resources.stop();
      stopNotices();
      unlistenArena();
    };
  });
</script>

<PrUrlModal />
<RepoSetupModal />

{#if showFullWelcome}
  <EmptyState />
{:else if viewPending}
  <div class="h-screen flex flex-col bg-ink-900 text-ink-50 overflow-hidden">
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="titlebar-drag h-11 px-4 border-b border-hairline bg-ink-870 flex items-center gap-2 shrink-0"
      style="padding-left: env(titlebar-area-x, 80px)"
      data-tauri-drag-region
      onmousedown={startWindowDrag}
    >
      <AppMark size={20} />
      <span class="text-sm">Easy Review</span>
    </div>
    <main class="flex-1 flex items-center justify-center p-8">
      <div class="max-w-md text-center">
        <div class="mx-auto mb-4 h-8 w-8 rounded-full border-2 border-ink-600 border-t-accent animate-spin"></div>
        <h1 class="text-base font-medium text-fg-1">Loading review...</h1>
        <p class="mt-2 text-sm text-fg-3">Waiting for the desktop backend to send the open tabs.</p>
      </div>
    </main>
    <Toast toasts={app.toasts} />
  </div>
{:else}

<div
  class="h-screen flex flex-col bg-ink-900 text-ink-50 overflow-hidden"
  style="--shell-bottom-chrome: {terminal.open ? '12px' : '28px'}"
>
  <TabStrip onToggleRightCollapse={rightRail.toggle} rightCollapsed={rightRail.collapsed} />

  <div class="flex-1 flex min-h-0 relative">
    {#if showDiff}
      <LeftSidebar collapsed={!layoutPanels.left} />
    {/if}

    <!-- The review window: top bar, view bar and banners over the page and its
         findings panel, as the design stacks them beside the side menu. -->
    <div class="flex-1 flex flex-col min-w-0 min-h-0">
      <TopBar />
      <ViewBar />
      <ConfigLoadBanner />
      {#if isReviewView}
        <StaleBanner />
        <LocalBranchBanner />
      {/if}

      <div class="flex-1 flex min-h-0">
        <main class="flex-1 flex min-w-0 min-h-0">
          {#if isSettingsView}
            <SettingsPage onBack={() => app.setMainView("diff")} />
          {:else}
          <div class="flex flex-1 min-w-0 min-h-0 flex-row">
            {#if showDiff}
              <div
                class="flex flex-1 min-w-0 min-h-0"
                style="flex: {diffColumnFlex};"
              >
                {#if isReviewView}
                  <!-- ADR 0116 -->
                  <div class="grid flex-1 min-w-0 min-h-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)]">
                    {#if reviewLayers.diff !== "absent"}
                      {@const hidden = reviewLayers.diff === "hidden"}
                      <div
                        class="[grid-area:1/1] flex min-w-0 min-h-0"
                        style={hiddenLayerStyle(hidden)}
                        inert={hidden}
                        aria-hidden={hidden}
                        data-testid="review-layer-diff"
                      >
                        <div style={tourTreeStyle(inTour)} inert={inTour} data-testid="tree-slot">
                          <FileTree collapsed={!layoutPanels.tree} />
                        </div>
                        {#if tourMissing}
                          <TourEmptyState />
                        {:else}
                          <DiffView />
                        {/if}
                      </div>
                    {/if}
                    {#if reviewLayers.waiting}
                      <div class="[grid-area:1/1] min-w-0 min-h-0 bg-bg" aria-busy="true" data-testid="review-layer-waiting"></div>
                    {/if}
                    {#if reviewLayers.overview !== "absent"}
                      {@const hidden = reviewLayers.overview === "hidden"}
                      <div
                        class="[grid-area:1/1] flex min-w-0 min-h-0"
                        style={hiddenLayerStyle(hidden)}
                        inert={hidden}
                        aria-hidden={hidden}
                        data-testid="review-layer-overview"
                      >
                        <OverviewView />
                      </div>
                    {/if}
                  </div>
                {:else if app.mainView === "agent-output"}
                  <AgentOutputView />
                {:else if app.mainView === "inbox"}
                  <InboxView />
                {:else if app.mainView === "log"}
                  <LogView />
                {:else}
                  <ExportReviewView />
                {/if}
              </div>
            {/if}
            {#if showBrowser && showDiff}
              <!-- svelte-ignore a11y_no_noninteractive_element_interactions (mouse-only drag handle; keyboard resizing is not implemented) -->
              <div
                class="w-1 shrink-0 cursor-col-resize hover:bg-accent/40 {resizingBrowserSplit ? 'bg-accent/60' : 'bg-ink-650'}"
                onmousedown={onBrowserSplitResizeStart}
                role="separator"
                aria-orientation="vertical"
                aria-label="Resize browser split"
              ></div>
            {/if}
            {#if showBrowser}
              <div
                class="flex flex-col min-w-0 min-h-0"
                style="flex: {showDiff ? 1 - browserSplitRatio : 1} 1 0%; min-width: 12rem;"
              >
                <BrowserView />
              </div>
            {/if}
          </div>
          {/if}
        </main>

        {#if showRightPanel}
          {#key pageView.current ? rightPanelIdentity(pageView.current) : "none"}
            {#if rightRail.collapsed}
              <CollapsedRightRail
                ai={pageView.current?.ai ?? null}
                onExpand={expandRightPanelToTab}
              />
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
        {/if}
      </div>
    </div>
  </div>

  {#if terminal.everOpened && browserLayout !== "fullscreen"}
    <div
      class="relative border-t border-hairline bg-ink-900 shrink-0 overflow-hidden"
      style="height: {terminal.open ? drawerHeight : 0}px"
    >
      <!--
        4px drag handle along the top edge. Sits above the border, captures
        mousedown to start resizing. While dragging we set `cursor: ns-resize`
        on body via the `dragging` class so the cursor doesn't flicker when
        the pointer briefly leaves the handle.
      -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions (mouse-only drag handle; keyboard resizing is not implemented) -->
      <div
        class="absolute -top-[2px] left-0 right-0 h-1 cursor-row-resize z-10 hover:bg-accent/40 {dragging ? 'bg-accent/60' : ''}"
        onmousedown={onResizeStart}
        role="separator"
        aria-orientation="horizontal"
        aria-label="Resize terminal drawer"
      ></div>
      <Terminal
        cwd={activeTabRoot}
        visible={terminal.open}
        refitToken={terminalRefitToken}
      />
    </div>
  {/if}

  <Toast toasts={app.toasts} />
  {#if app.error}
    <div class="fixed bottom-12 left-1/2 -translate-x-1/2 bg-[color-mix(in_srgb,var(--color-error)_18%,var(--color-bg))] border border-error/70 text-error text-xs font-mono px-4 py-2 rounded shadow-lg z-50 max-w-[80vw] truncate">
      ⚠ {app.error}
    </div>
  {/if}
  <CommandPalette />
  <AiReviewFilesModal />
  <ProfessorFocusModal />

  <ArenaLauncher
    open={arena.launcherOpen}
    onClose={() => arena.closeLauncher()}
    preset={arena.lastConfig?.reviewers}
  />
  <ArenaRunningPanel
    open={arena.runningOpen}
    minimized={arena.runningMinimized}
    config={arena.lastConfig}
    liveRuns={arena.liveRuns}
    liveRunStates={arena.liveRunStates}
    snapshot={arena.liveSnapshot}
    progress={arena.progress}
    startedAt={arena.runStartedAt}
    onMinimize={() => arena.minimizeRunning()}
    onRestore={() => arena.restoreRunning()}
    onCancel={() => void arena.cancelRun()}
    onComplete={() => {
      /* Terminal handling (Review tab vs Arena overlay) lives in arena.svelte refreshLiveRun. */
    }}
  />
  {#if arena.overlayOpen && arena.overlaySnapshot}
    <ArenaOverlay
      open={true}
      snapshot={arena.overlaySnapshot}
      flowAcceptance={arena.flowAcceptanceOrigin?.runId === arena.overlayRunId}
      bind:layoutMode={arena.layoutMode}
      onClose={() => arena.closeOverlay()}
      onNewRun={() => {
        arena.closeOverlay();
        arena.openLauncher();
      }}
    />
  {/if}

  {#if showWelcomeOverlay}
    <div class="fixed inset-0 z-[200]">
      <EmptyState overlay />
    </div>
  {/if}
</div>
{/if}
