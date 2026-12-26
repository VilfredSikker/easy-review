<script lang="ts">
  import "@fontsource/dm-sans/400.css";
  import "@fontsource/dm-sans/500.css";
  import "@fontsource/dm-sans/600.css";
  import "@fontsource/dm-sans/700.css";
  import "@fontsource/jetbrains-mono/400.css";
  import "@fontsource/jetbrains-mono/500.css";
  import "../app.css";
  import { onDestroy, onMount, untrack, type Snippet } from "svelte";
  import type { Attachment } from "svelte/attachments";
  import { page } from "$app/state";
  import { resolve } from "$app/paths";
  import { afterNavigate, goto, preloadCode } from "$app/navigation";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { isSpikeRoute } from "$lib/pages/prTab";
  import { resources } from "$lib/stores/resourceStore";
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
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
  import { createNavigator, setNavigator, type NavigatorDeps } from "$lib/nav/navigator";
  import { RouteFollower } from "$lib/nav/routeFollower";
  import { isTabRoute, routeIdOf } from "$lib/nav/routes";
  import { createViewRouter, routeShowsBrowser, viewOfRoute } from "$lib/nav/viewRouter";
  import { createBackend, setBackend } from "$lib/backend/backend";
  import { bootLog } from "$lib/devlog/bootLog";
  import { startPerfMonitor } from "$lib/perf/monitor";
  import { createViewSwitchProfiler } from "$lib/viewSwitchProfile";
  import { welcomeFillsWindow } from "$lib/welcomeVisibility";
  import { sidebarProjects, sidebarProjectsLoaded } from "$lib/sidebarReads";
  import { isReviewMainView } from "$lib/stores/reviewPageModel";
  import { showOverviewSection, type OverviewSection } from "$lib/components/overview/overviewNav";
  import { isSecondaryTab, type SecondaryRightPanelTab } from "$lib/rightPanelTabs";
  import { terminal } from "$lib/stores/terminal.svelte";
  import { rightRail } from "$lib/stores/rightRail.svelte";
  import { layoutPanels } from "$lib/stores/layoutPanels.svelte";
  import { rightPanelTab, type RightPanelTab } from "$lib/stores/rightPanelTab.svelte";
  import { browser } from "$lib/stores/browser.svelte";
  import { refHighlight } from "$lib/stores/referenceHighlight.svelte";
  import { resolveTabRoot } from "$lib/resolveTabRoot";
  import { installExternalLinkGuard } from "$lib/openExternalUrl";
  import { applyTheme } from "$lib/themes";
  import { sessionResource } from "$lib/stores/sessionResource.svelte";
  import { rightPanelIdentity } from "$lib/viewIdentity";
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
  import LoadingScreen from "$lib/components/shell/LoadingScreen.svelte";
  import Terminal from "$lib/components/Terminal.svelte";
  import BrowserView from "$lib/components/BrowserView.svelte";

  const { children }: { children: Snippet } = $props();

  const pageRoutes = new Set(
    Object.keys(import.meta.glob("./**/+page.svelte")).map((file) => file.slice(1, -"/+page.svelte".length) || "/"),
  );

  const backend = createBackend({
    resources,
    log: (level, source, message) => app.pushLog(level, source, message),
  });
  backend.start();
  setBackend(backend);
  const detachBootLog = bootLog()?.attach(backend.log);

  const nav = setNavigator(
    createNavigator({
      goto: goto as NavigatorDeps["goto"],
      page,
      preloadCode: preloadCode as NavigatorDeps["preloadCode"],
      afterNavigate,
      resolve: resolve as NavigatorDeps["resolve"],
    }),
  );
  const follower = new RouteFollower({
    nav,
    resources: { load: (key) => backend.resources.load(key) },
    send: (command) => backend.resources.send(command),
    toasts: { error: (text) => app.showToast("error", text) },
    served: (route) => pageRoutes.has(routeIdOf(route)),
  });
  const stopFollowingTabs = backend.resources.onAccept({ kind: "tabs" }, ({ value }) => {
    if (value.kind === "tabs") follower.accepted(value);
  });
  const detachRouter = app.attachRouter(
    createViewRouter({
      nav,
      activeTab: () => tabsResource.activeKey,
      inTour: () => pageView.current?.mode === "tour",
      pendingSelect: () => follower.pendingSelect,
    }),
  );
  const viewSwitchProfiler = createViewSwitchProfiler();
  nav.afterNavigate(() => {
    const route = nav.current;
    app.followRoute(viewOfRoute(route));
    viewSwitchProfiler.observe({ view: route?.to ?? "none", mode: pageView.current?.mode ?? "" });
  });
  const stopPerfMonitor = startPerfMonitor({
    context: () => ({
      route: nav.current?.to ?? "none",
      diff_view: app.diffViewMode,
      page_mode: pageView.current?.mode ?? "none",
    }),
  });

  onDestroy(() => {
    stopPerfMonitor();
    detachRouter();
    stopFollowingTabs();
    detachBootLog?.();
    backend.stop();
  });

  const followTheme: Attachment = () => {
    if (!pageView.current) return;
    const theme = applyTheme(sessionResource.theme);
    if (app.currentSyntaxTheme !== theme.syntaxThemeId) app.currentSyntaxTheme = theme.syntaxThemeId;
  };

  const route = $derived(nav.current);
  const onTab = $derived(route !== null && isTabRoute(route));
  const welcomeFull = $derived(
    route?.to === "welcome" &&
      welcomeFillsWindow({
        loading: !sidebarProjectsLoaded(),
        projects: sidebarProjects(pageView.current).length,
        asked: app.showEmptyState,
      }),
  );
  const chromeless = $derived(route?.to === "home" || welcomeFull);
  const showWelcomeOverlay = $derived(app.showEmptyState && route?.to !== "welcome");

  let drawerHeight = $state(280);

  const RIGHT_PANEL_MIN = 280;
  const RIGHT_PANEL_MAX_FRAC = 0.6;
  const RIGHT_PANEL_DEFAULT = 340;
  const RIGHT_PANEL_STORAGE_KEY = "rightPanelWidth";

  let rightPanelWidth = $state(RIGHT_PANEL_DEFAULT);
  let resizingRightPanel = $state(false);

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

  function remember(key: string, value: number): boolean {
    try {
      localStorage.setItem(key, String(value));
      return true;
    } catch {
      return false;
    }
  }

  function recalled(key: string): number {
    try {
      const raw = localStorage.getItem(key);
      return raw ? Number(raw) : NaN;
    } catch {
      return NaN;
    }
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
      remember(RIGHT_PANEL_STORAGE_KEY, rightPanelWidth);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  }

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
      remember(DRAWER_STORAGE_KEY, drawerHeight);
      terminalRefitToken += 1;
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  }

  const browserLayout = $derived(browser.layout);
  const browserConcealed = $derived(!routeShowsBrowser(route) || !browser.open);
  const isSettingsView = $derived(route?.to === "settings");
  const showDiff = $derived(!isSettingsView && browserLayout !== "fullscreen");
  const showPage = $derived(isSettingsView || browserLayout !== "fullscreen");
  const isReviewView = $derived(onTab && isReviewMainView(app.mainView));
  const showRightPanel = $derived(onTab && showDiff && app.mainView === "diff");

  let heldSplitRatio = $state<number | null>(null);
  let resizingBrowserSplit = $state(false);
  let splitDebounce: ReturnType<typeof setTimeout> | null = null;
  const storedSplitRatio = $derived(Number.isFinite(browser.splitRatio) ? browser.splitRatio : 0.45);
  const browserSplitRatio = $derived(heldSplitRatio ?? storedSplitRatio);
  const browserSplitWithDiff = $derived(!browserConcealed && browserLayout === "split");
  const diffColumnFlex = $derived(browserSplitWithDiff ? `${browserSplitRatio} 1 0%` : "1 1 0%");

  function onBrowserSplitResizeStart(e: MouseEvent) {
    e.preventDefault();
    resizingBrowserSplit = true;
    const row = (e.currentTarget as HTMLElement).parentElement;
    if (!row) return;
    const rect = row.getBoundingClientRect();

    const onMove = (ev: MouseEvent) => {
      const frac = (ev.clientX - rect.left) / rect.width;
      heldSplitRatio = Math.min(0.65, Math.max(0.35, frac));
    };
    const onUp = () => {
      resizingBrowserSplit = false;
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      if (splitDebounce) clearTimeout(splitDebounce);
      splitDebounce = setTimeout(() => {
        const sent = heldSplitRatio;
        if (sent === null) return;
        void browser.setSplitRatio(sent).finally(() => {
          if (heldSplitRatio === sent && !resizingBrowserSplit) heldSplitRatio = null;
        });
      }, 150);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  }

  const activeTabRoot = $derived(resolveTabRoot(pageView.current, tabsResource.tabs[tabsResource.active]));

  // eslint-disable-next-line er/no-effect -- the arena still syncs from pageView; PS15b replaces this with getters over its keys
  $effect(() => {
    void pageView.current;
    arena.syncFromSnapshot();
  });

  onMount(() => {
    const height = recalled(DRAWER_STORAGE_KEY);
    if (Number.isFinite(height)) drawerHeight = clampDrawerHeight(height);
    const width = recalled(RIGHT_PANEL_STORAGE_KEY);
    if (Number.isFinite(width)) rightPanelWidth = clampRightPanelWidth(width);
    void import("$lib/dev/log").then(({ initDevLog }) => initDevLog());
  });

  const shellListeners: Attachment = () =>
    untrack(() => {
      const stopSwitchProfiler = viewSwitchProfiler.start();
      startNotices();
      const cleanupKeyboard = initKeyboard();
      const cleanupPageFocus = watchPageFocus(window, {
        browserShown: () => browser.layout !== "hidden",
        windowFocused: () => getCurrentWindow().isFocused(),
        dismiss: () => refHighlight.closePopover(),
      });
      const cleanupLinkGuard = installExternalLinkGuard();
      const unlistenArena = followRunProgress(() => arena.onRevision());
      return () => {
        cleanupKeyboard();
        cleanupPageFocus();
        cleanupLinkGuard();
        stopSwitchProfiler();
        stopNotices();
        unlistenArena();
      };
    });
</script>

<div class="contents" {@attach followTheme}>
  {#if isSpikeRoute(page.route.id)}
    {@render children()}
  {:else}
    <div class="contents" {@attach shellListeners}>
      <PrUrlModal />
      <RepoSetupModal />

      {#if chromeless}
        {@render children()}
      {:else if pageView.current === null}
        <LoadingScreen />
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
                  <div class="flex flex-1 min-w-0 min-h-0 flex-row">
                    {#if showPage}
                      <div class="flex flex-1 min-w-0 min-h-0" style="flex: {diffColumnFlex};">
                        {@render children()}
                      </div>
                    {/if}
                    {#if browserSplitWithDiff && showPage}
                      <!-- svelte-ignore a11y_no_noninteractive_element_interactions (mouse-only drag handle; keyboard resizing is not implemented) -->
                      <div
                        class="w-1 shrink-0 cursor-col-resize hover:bg-accent/40 {resizingBrowserSplit ? 'bg-accent/60' : 'bg-ink-650'}"
                        onmousedown={onBrowserSplitResizeStart}
                        role="separator"
                        aria-orientation="vertical"
                        aria-label="Resize browser split"
                      ></div>
                    {/if}
                    <div
                      class="flex flex-col min-w-0 min-h-0"
                      class:hidden={browserConcealed}
                      style="flex: {showPage ? 1 - browserSplitRatio : 1} 1 0%; min-width: 12rem;"
                    >
                      <BrowserView concealed={browserConcealed} />
                    </div>
                  </div>
                </main>

                {#if showRightPanel}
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
                {/if}
              </div>
            </div>
          </div>

          {#if terminal.everOpened && browserLayout !== "fullscreen"}
            <div
              class="relative border-t border-hairline bg-ink-900 shrink-0 overflow-hidden"
              style="height: {terminal.open ? drawerHeight : 0}px"
            >
              <!-- svelte-ignore a11y_no_noninteractive_element_interactions (mouse-only drag handle; keyboard resizing is not implemented) -->
              <div
                class="absolute -top-[2px] left-0 right-0 h-1 cursor-row-resize z-10 hover:bg-accent/40 {dragging ? 'bg-accent/60' : ''}"
                onmousedown={onResizeStart}
                role="separator"
                aria-orientation="horizontal"
                aria-label="Resize terminal drawer"
              ></div>
              <Terminal cwd={activeTabRoot} visible={terminal.open} refitToken={terminalRefitToken} />
            </div>
          {/if}

          {#if app.error}
            <div class="fixed bottom-12 left-1/2 -translate-x-1/2 bg-[color-mix(in_srgb,var(--color-error)_18%,var(--color-bg))] border border-error/70 text-error text-xs font-mono px-4 py-2 rounded shadow-lg z-50 max-w-[80vw] truncate">
              ⚠ {app.error}
            </div>
          {/if}
          <CommandPalette />
          <AiReviewFilesModal />
          <ProfessorFocusModal />

          <ArenaLauncher open={arena.launcherOpen} onClose={() => arena.closeLauncher()} preset={arena.lastConfig?.reviewers} />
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
            onComplete={() => {}}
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
      <Toast toasts={app.toasts} />
    </div>
  {/if}
</div>
