<script lang="ts">
  import { onMount, onDestroy, untrack } from "svelte";
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { holdBrowserAnnotations } from "$lib/stores/annotationsResource.svelte";
  import { browserView, tabsResource } from "$lib/stores/tabsResource.svelte";
  import { browser, type PageStep } from "$lib/stores/browser.svelte";
  import { BLANK_BROWSER_URL, splitAddress } from "$lib/stores/browserUrl";
  import { copyToClipboard } from "$lib/clipboard";
  import { ConfirmGate } from "$lib/confirmGate";
  import { copyAnnotations, type AnnotationCopyScope } from "$lib/annotationCopy";
  import { exportOptions } from "$lib/stores/exportOptions.svelte";
  import { exportReview } from "$lib/tabCommands";
  import {
    browserAttach,
    browserMenu,
    browserPresent,
    browserSendToPage,
    browserSetAnnotateMode,
    listenBrowserRuntime,
    type PaneRect,
  } from "$lib/stores/browserHost";
  import {
    failureFor,
    paneOutcome,
    paneStep,
    POPUP_NOTICE_MS,
    popupNoticeKey,
    type PaneFailure,
  } from "$lib/browserPane";
  import { acceptsRuntimeMessage, readyDocument, runtimeRecord } from "$lib/browserRuntime";
  import { isExternalHttpUrl, openExternalUrl } from "$lib/openExternalUrl";
  import type { TabKey } from "$lib/protocol/generated/TabKey";
  import AnnotationStrip from "./AnnotationStrip.svelte";
  import { annotationStrip } from "$lib/stores/annotationStrip.svelte";
  import { selectionTarget } from "$lib/annotationStrip";
  import { stringField } from "$lib/browserPayload";
  import {
    anchorUpdates,
    detached,
    documentToken,
    markerItems,
    pageAnnotations,
    pagesOf,
    markersMessage,
    runtimeDocument,
    scrollToMarkerMessage,
    SELECTION_CLEARED,
    staleWriter,
  } from "$lib/browserMarkers";
  import type { BrowserAnchor } from "$lib/protocol/generated/BrowserAnchor";
  import type { BrowserAnnotationRow } from "$lib/protocol/generated/BrowserAnnotationRow";
  import type { BrowserRuntimeMessage } from "$lib/protocol/generated/BrowserRuntimeMessage";

  const { concealed = false }: { concealed?: boolean } = $props();

  let clearPageArmed = $state(false);
  let clearAllArmed = $state(false);
  const clearPageGate = new ConfirmGate(3000, (v) => (clearPageArmed = v));
  const clearAllGate = new ConfirmGate(3000, (v) => (clearAllArmed = v));
  const activeTab = $derived(tabsResource.activeKey);
  const showBrowserPane = $derived(browser.open);
  const nativeWebviewVisible = $derived(showBrowserPane);

  let urlInput = $state(browser.address);
  /** True while the URL bar has focus — blocks poll-driven overwrites while typing. */
  let urlBarFocused = $state(false);
  let urlEl = $state<HTMLInputElement | null>(null);
  const iconBtn =
    "grid h-7 w-7 shrink-0 place-items-center rounded-[7px] hover:bg-card hover:text-fg aria-pressed:bg-card aria-pressed:text-accent aria-pressed:shadow-[inset_0_0_0_1px_var(--color-border)]";
  const hasPage = $derived(
    activeTab !== null && browser.url.trim() !== "" && browser.url !== BLANK_BROWSER_URL,
  );
  const addressParts = $derived(splitAddress(urlInput));
  const savedAnnotations = $derived.by(() => {
    if (!concealed) holdBrowserAnnotations();
    return pageView.current?.browser_annotations?.rows ?? [];
  });
  const pageAnnotationCount = $derived(pageAnnotations(savedAnnotations, browser.url).length);
  const pageHasAnnotations = $derived(pageAnnotationCount > 0);
  const copyable = (a: BrowserAnnotationRow) => !(exportOptions.prefs.onlyUnresolved && detached(a));
  const copyablePageCount = $derived(pageAnnotations(savedAnnotations, browser.url).filter(copyable).length);
  const copyableTotal = $derived(savedAnnotations.filter(copyable).length);
  const reloadUrl = $derived(browser.url.trim() || urlInput.trim());
  const canReload = $derived(
    activeTab !== null && reloadUrl !== "" && reloadUrl !== BLANK_BROWSER_URL,
  );
  const nav = $derived(browser.nav);
  const canGoBack = $derived(hasPage && nav.can_go_back);
  const canGoForward = $derived(hasPage && nav.can_go_forward);
  const pageLoading = $derived(hasPage && nav.loading);

  function openMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    void browserMenu(r.left, r.bottom + 4, {
      canClearPage: pageHasAnnotations,
      canClearAll: savedAnnotations.length > 0,
      canCopyPage: copyablePageCount > 0,
      canCopyAll: copyableTotal > 0,
      canCopyLink: hasPage,
      confirmClearPage: clearPageArmed,
      confirmClearAll: clearAllArmed,
    }, onMenuAction).catch((err) => console.warn("[er] browser menu failed", err));
  }

  function resetPendingClear() {
    clearPageGate.reset();
    clearAllGate.reset();
  }

  function toggleAnnotate() {
    void browser.setAnnotateMode(!browser.annotateMode);
  }

  const pendingClearScope = $derived(`${activeTab}|${currentPageUrl()}`);
  $effect(() => {
    void pendingClearScope;
    untrack(resetPendingClear);
  });

  function onMenuAction(action: string) {
    switch (action) {
      case "clear_page":
        void clearAnnotationsPage();
        break;
      case "clear_all":
        void clearAnnotationsAll();
        break;
      case "copy_page":
        copyAnnotationsFor("page");
        break;
      case "copy_all":
        copyAnnotationsFor("all");
        break;
      case "copy_link":
        void copyLink();
        break;
    }
  }

  function copyAnnotationsFor(scope: AnnotationCopyScope) {
    void copyAnnotations(scope, currentPageUrl(), {
      render: exportReview,
      copy: copyToClipboard,
      toast: (kind, message) => app.showToast(kind, message),
      onlyUnresolved: exportOptions.prefs.onlyUnresolved,
    });
  }

  const canOpenExternally = $derived(hasPage && isExternalHttpUrl(currentPageUrl()));

  function openCurrentExternally() {
    const url = currentPageUrl();
    if (!isExternalHttpUrl(url)) return;
    void openExternalUrl(url);
  }

  async function copyLink() {
    const url = currentPageUrl();
    if (!url) return;
    try {
      await copyToClipboard(url);
    } catch (err) {
      console.warn("[er] copy link failed", err);
    }
  }
  let lastUrlSyncTab = $state<TabKey | null | undefined>(undefined);
  let lastSnapUrl = $state(browser.address);
  /** Native child webview pane (transparent hole in the main UI). */
  let browserPaneEl = $state<HTMLDivElement | null>(null);
  let paneWidth = $state(0);
  let paneHeight = $state(0);

  let paneLoading = $state(false);
  let openedTab = $state<TabKey | null>(null);
  let failure = $state<PaneFailure | null>(null);
  const shownFailure = $derived(failureFor(failure, activeTab));

  const presentVisible = $derived(!concealed && nativeWebviewVisible && hasPage && shownFailure === null);
  let pagesPreserved = $state(true);
  let presentFrame: number | null = null;
  let presented: { tab: TabKey; bounds: PaneRect | null } | null = null;
  let moving: Element[] = [];
  let movingFrames = 0;
  const MOVING_FRAME_CAP = 120;

  function measurePane(): PaneRect | null {
    if (!browserPaneEl || !presentVisible) return null;
    const rect = browserPaneEl.getBoundingClientRect();
    paneWidth = rect.width;
    paneHeight = rect.height;
    if (rect.width < 1 || rect.height < 1) return null;
    return { x: rect.left, y: rect.top, width: rect.width, height: rect.height };
  }

  function samePresent(tab: TabKey, bounds: PaneRect | null): boolean {
    if (presented === null || presented.tab !== tab) return false;
    const last = presented.bounds;
    if (last === null || bounds === null) return last === bounds;
    return (
      last.x === bounds.x &&
      last.y === bounds.y &&
      last.width === bounds.width &&
      last.height === bounds.height
    );
  }

  function presentPane() {
    presentFrame = null;
    const tab = activeTab;
    if (tab === null) return;
    const bounds = measurePane();
    if (!samePresent(tab, bounds)) {
      presented = { tab, bounds };
      browserPresent(tab, bounds).then(
        (answer) => {
          pagesPreserved = answer.pagesPreserved;
        },
        () => {
          presented = null;
        },
      );
    }
    moving = moving.filter((el) => el.isConnected);
    movingFrames += 1;
    if (movingFrames > MOVING_FRAME_CAP) moving = [];
    if (moving.length > 0) schedulePresent();
  }

  function schedulePresent() {
    if (presentFrame !== null || typeof requestAnimationFrame === "undefined") return;
    presentFrame = requestAnimationFrame(presentPane);
  }

  function syncPaneBounds(): Promise<void> {
    schedulePresent();
    return Promise.resolve();
  }

  function onTransitionStart(e: TransitionEvent) {
    if (e.target instanceof Element && !moving.includes(e.target)) moving.push(e.target);
    movingFrames = 0;
    schedulePresent();
  }

  function onTransitionEnd(e: TransitionEvent) {
    moving = moving.filter((el) => el !== e.target);
    schedulePresent();
  }

  function settle(tab: TabKey, err: unknown, url: string, navigate: boolean, toasted = false) {
    paneLoading = false;
    const outcome = paneOutcome(err, tab, url, navigate);
    if (outcome.kind === "invalid") {
      if (!toasted) app.showToast("error", outcome.message);
    } else if (outcome.kind === "failed") {
      console.warn("[er] review browser failed", err);
      failure = outcome.failure;
    }
  }

  function cleared(tab: TabKey) {
    if (failure?.tab === tab) failure = null;
  }

  async function openNativeBrowser(url: string, tab: TabKey) {
    paneLoading = true;
    markWaitingForReadiness();
    try {
      await browserAttach(url, tab);
      cleared(tab);
      await syncPaneBounds();
    } catch (err) {
      settle(tab, err, url, false);
    }
  }

  async function navigateBrowser(url: string, tab: TabKey | null = activeTab): Promise<boolean> {
    if (!url.trim() || url === BLANK_BROWSER_URL || tab === null) return false;
    paneLoading = true;
    markWaitingForReadiness();
    try {
      await browser.navigate(url, tab);
      cleared(tab);
      await syncPaneBounds();
      return true;
    } catch (err) {
      settle(tab, err, url, true, true);
      return false;
    }
  }

  async function retry() {
    const shown = shownFailure;
    if (!shown) return;
    failure = null;
    if (shown.navigate) {
      await navigateBrowser(shown.url, shown.tab);
    } else {
      openedTab = null;
    }
  }

  const paneFailure = $derived(
    shownFailure ?? (hasPage && nav.failure ? { url: nav.failure.url, message: nav.failure.message } : null),
  );

  const popupKey = $derived(popupNoticeKey(activeTab, hasPage, nav));
  let dismissedPopup = $state<string | null>(null);
  const popupNotice = $derived(popupKey !== null && popupKey !== dismissedPopup ? nav.opened_externally : null);
  $effect(() => {
    const key = popupKey;
    if (key === null) return;
    const timer = setTimeout(() => {
      dismissedPopup = key;
    }, POPUP_NOTICE_MS);
    return () => clearTimeout(timer);
  });

  async function retryFailure() {
    if (shownFailure) return retry();
    const failed = nav.failure;
    if (failed) await navigateBrowser(failed.url, activeTab);
  }

  function openShownFailureExternally() {
    if (paneFailure && isExternalHttpUrl(paneFailure.url)) void openExternalUrl(paneFailure.url);
  }

  $effect(() => {
    const tab = activeTab;
    const url = browser.url;
    const step = paneStep(nativeWebviewVisible, tab, openedTab, url);
    if (step === "hide") {
      openedTab = null;
      return;
    }
    if (step === "none" || tab === null) return;
    openedTab = tab;
    if (step === "open") {
      void openNativeBrowser(url.trim(), tab);
    } else {
      urlInput = "";
    }
  });

  let loadingTimer: ReturnType<typeof setTimeout> | null = null;
  $effect(() => {
    if (!paneLoading) return;
    if (loadingTimer !== null) clearTimeout(loadingTimer);
    loadingTimer = setTimeout(() => {
      paneLoading = false;
    }, 30_000);
    return () => {
      if (loadingTimer !== null) clearTimeout(loadingTimer);
    };
  });

  type AnnotationReadiness = "waiting" | "ready" | "unsupported";
  let annotationReadiness = $state<AnnotationReadiness>("waiting");
  const READINESS_BADGE_CLASS: Record<AnnotationReadiness, string> = {
    ready: "text-success bg-success/15",
    unsupported: "text-error bg-error/15",
    waiting: "text-warning bg-warning/15",
  };

  let readiedDocument: string | null = null;

  let readinessTimer: ReturnType<typeof setTimeout> | null = null;
  /** Avoid re-arming the readiness timer on every snapshot poll. */
  let readinessContextKey = $state<string | null>(null);

  function annotationReadinessKey(): string {
    return `${activeTab}|${browser.url}|${browser.annotateMode}`;
  }

  function markWaitingForReadiness() {
    annotationReadiness = "waiting";
    if (readinessTimer !== null) clearTimeout(readinessTimer);
    readinessTimer = setTimeout(() => {
      if (annotationReadiness === "waiting") annotationReadiness = "unsupported";
    }, 1500);
  }

  function markAnnotationReady() {
    annotationReadiness = "ready";
    if (readinessTimer !== null) {
      clearTimeout(readinessTimer);
      readinessTimer = null;
    }
  }

  async function sendToPage(payload: Record<string, unknown>, page = browser.url): Promise<boolean> {
    const tab = activeTab;
    if (tab === null) return false;
    try {
      return await browserSendToPage(payload, tab, page);
    } catch (err) {
      console.warn("[er] browserSendToPage failed", err);
      return false;
    }
  }

  function currentPageUrl(): string {
    return browser.url.trim() || urlInput.trim();
  }

  async function clearInPageAnnotationUi() {
    if (!showBrowserPane) return;
    await sendToPage(SELECTION_CLEARED);
    await sendMarkers([]);
  }

  let sentMarkers: string | null = null;
  let pageAnchors: Record<string, BrowserAnchor> = {};
  let readiedToken = "";
  let markedFor: string | null = null;
  let markedIds: ReadonlySet<string> = new Set();
  const staleWrites = staleWriter({
    annotations: () => pageView.current?.browser_annotations?.rows ?? [],
    write: (updates) => void app.cmd("update_browser_annotation_anchors", { updates }),
  });

  async function sendMarkers(items: ReturnType<typeof markerItems>, key: string | null = null) {
    sentMarkers = key;
    if (markedFor !== readiedDocument) staleWrites.cancel();
    markedFor = readiedDocument;
    markedIds = new Set(items.map((item) => item.id));
    const sent = await sendToPage(markersMessage(readiedToken, items));
    if (!sent && sentMarkers === key) sentMarkers = null;
    if (sent) revealMarker();
  }

  function revealMarker() {
    const id = browser.revealMarkerId;
    if (id === null || !markedIds.has(id) || markedFor !== readiedDocument) return;
    browser.revealMarkerId = null;
    void sendToPage(scrollToMarkerMessage(readiedToken, id));
  }

  function syncMarkersToPage(force = false) {
    if (!showBrowserPane || !browser.url.trim() || browser.url === BLANK_BROWSER_URL) return;
    const items = markerItems(pageView.current?.browser_annotations?.rows ?? [], browser.url);
    const key = `${activeTab}|${readiedDocument}|${JSON.stringify(items)}`;
    if (!force && key === sentMarkers) return;
    if (force) pageAnchors = {};
    void sendMarkers(items, key);
  }

  function onAnchors(from: string, updates: BrowserAnchor[]) {
    if (from !== markedFor) return;
    for (const update of updates) if (markedIds.has(update.id)) pageAnchors[update.id] = update;
    staleWrites.offer(updates, markedIds);
  }

  const SYNC_MARKERS_DEBOUNCE_MS = 120;
  let syncMarkersTimer: ReturnType<typeof setTimeout> | null = null;

  function scheduleSyncMarkers() {
    if (syncMarkersTimer !== null) clearTimeout(syncMarkersTimer);
    syncMarkersTimer = setTimeout(() => {
      syncMarkersTimer = null;
      syncMarkersToPage();
    }, SYNC_MARKERS_DEBOUNCE_MS);
  }

  async function syncAnnotateModeToPage() {
    if (!showBrowserPane) return;
    const tab = activeTab;
    if (tab === null) return;
    try {
      await browserSetAnnotateMode(browser.annotateMode, tab);
    } catch (err) {
      console.warn("[er] browserSetAnnotateMode failed", err);
    }
  }

  async function go() {
    const tab = browserView.tab;
    const target = urlInput.trim();
    if (!target || target === BLANK_BROWSER_URL || tab === null) return;
    if (await navigateBrowser(target, tab)) urlEl?.blur();
  }

  function refresh() {
    const url = browser.url.trim() || urlInput.trim();
    if (!url || url === BLANK_BROWSER_URL) return;
    markWaitingForReadiness();
    void stepPage("reload");
  }

  async function stepPage(step: PageStep) {
    const tab = activeTab;
    if (tab === null || !hasPage) return;
    await browser.step(step, tab);
  }

  function applyPageLocation(href: string) {
    if (href === BLANK_BROWSER_URL) return;
    if (!urlBarFocused) urlInput = href;
    if (href !== browser.url) {
      void browser.setUrl(href);
    }
  }

  function onUrlKeydown(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      void go();
    }
  }

  function close() {
    void browser.setLayout("hidden");
    void browser.setAnnotateMode(false);
  }

  // Two-step inline confirm (native confirm() is a no-op in the Tauri webview).

  async function clearAnnotationsPage() {
    const onPage = pageAnnotations(pageView.current?.browser_annotations?.rows ?? [], currentPageUrl());
    if (onPage.length === 0) return;
    if (!clearPageGate.armed) {
      clearPageGate.arm();
      return;
    }
    clearPageGate.reset();
    await clearInPageAnnotationUi();
    for (const page of pagesOf(onPage)) await app.cmd("clear_browser_annotations", { page });
    syncMarkersToPage();
  }

  async function clearAnnotationsAll() {
    if ((pageView.current?.browser_annotations?.rows.length ?? 0) === 0) return;
    if (!clearAllGate.armed) {
      clearAllGate.arm();
      return;
    }
    clearAllGate.reset();
    await clearInPageAnnotationUi();
    await app.cmd("clear_browser_annotations", { page: null });
    syncMarkersToPage();
  }

  function onPaneReady() {
    paneLoading = false;
    void syncPaneBounds();
    syncMarkersToPage(true);
  }

  /** Any of these means the page script is alive and answering. */
  const READY_MARKERS = ["__er_location", "__er_ready"];

  /** Checked in order; the first that returns true has handled the payload. */
  const PAYLOAD_HANDLERS: ((data: Record<string, unknown>) => boolean)[] = [
    (data) => {
      if (data.__er_annotate_off !== true) return false;
      void browser.setAnnotateMode(false);
      return true;
    },
    (data) => {
      if (!data.__er_ready) return false;
      const readyHref = stringField(data, "href");
      if (readyHref) applyPageLocation(readyHref);
      void syncAnnotateModeToPage();
      return true;
    },
    (data) => {
      if (!data.__er_location) return false;
      const href = stringField(data, "href");
      if (href) applyPageLocation(href);
      return true;
    },
  ];

  function handleBrowserPayload(data: Record<string, unknown>) {
    if (READY_MARKERS.some((key) => key in data)) markAnnotationReady();
    for (const handle of PAYLOAD_HANDLERS) {
      if (handle(data)) return;
    }
  }

  let resizeObserver: ResizeObserver | null = null;
  let unlistenBrowser: (() => void) | null = null;

  function onSelection(message: BrowserRuntimeMessage) {
    const tab = activeTab;
    if (tab === null || !browser.annotateMode) return;
    const target = selectionTarget(message, { width: paneWidth, height: paneHeight });
    if (target === null) return;
    void annotationStrip.select(tab, message, target, browser.draft);
  }

  onMount(() => {
    if (browser.annotateMode) markWaitingForReadiness();
    void listenBrowserRuntime((message) => {
      if (!acceptsRuntimeMessage(message, activeTab, nav.generation)) return;
      const anchors = anchorUpdates(message);
      if (anchors !== null) {
        if (activeTab !== null) annotationStrip.anchors(activeTab, message, browser.draft);
        onAnchors(runtimeDocument(message), anchors);
        return;
      }
      const kind = message.message.body.kind;
      if (kind === "select" || kind === "region_select") {
        onSelection(message);
        return;
      }
      const ready = readyDocument(message);
      if (ready !== null) {
        if (ready === readiedDocument) return;
        readiedDocument = ready;
        readiedToken = documentToken(message);
      }
      const payload = runtimeRecord(message);
      if (payload === null) return;
      handleBrowserPayload(payload);
      if ((payload as { __er_ready?: boolean }).__er_ready) {
        onPaneReady();
        markAnnotationReady();
        syncAnnotateModeToPage();
        syncMarkersToPage();
      }
    }).then((fn) => {
      unlistenBrowser = fn;
    });
    if (browserPaneEl && typeof ResizeObserver !== "undefined") {
      resizeObserver = new ResizeObserver(schedulePresent);
      resizeObserver.observe(browserPaneEl);
    }
    window.addEventListener("resize", schedulePresent);
    document.addEventListener("transitionrun", onTransitionStart, true);
    document.addEventListener("transitionend", onTransitionEnd, true);
    document.addEventListener("transitioncancel", onTransitionEnd, true);
    schedulePresent();
  });

  onDestroy(() => {
    unlistenBrowser?.();
    resetPendingClear();
    resizeObserver?.disconnect();
    window.removeEventListener("resize", schedulePresent);
    document.removeEventListener("transitionrun", onTransitionStart, true);
    document.removeEventListener("transitionend", onTransitionEnd, true);
    document.removeEventListener("transitioncancel", onTransitionEnd, true);
    if (presentFrame !== null) cancelAnimationFrame(presentFrame);
    moving = [];
    if (readinessTimer !== null) clearTimeout(readinessTimer);
    if (syncMarkersTimer !== null) clearTimeout(syncMarkersTimer);
    staleWrites.cancel();
    void sendMarkers([]);
  });

  // Sync URL bar from tab state when switching tabs or when committed URL changes
  // (Go, in-page navigation) — never while the user is typing (snapshot polls).
  $effect(() => {
    const tab = activeTab;
    const snapUrl = browser.address;
    if (tab !== lastUrlSyncTab) {
      lastUrlSyncTab = tab;
      lastSnapUrl = snapUrl;
      urlInput = snapUrl;
      return;
    }
    if (urlBarFocused) return;
    if (snapUrl !== lastSnapUrl) {
      lastSnapUrl = snapUrl;
      urlInput = snapUrl;
    }
  });

  $effect(() => {
    if (!browser.annotateMode) {
      readinessContextKey = null;
      syncAnnotateModeToPage();
      return;
    }
    if (showBrowserPane) {
      const key = annotationReadinessKey();
      if (readinessContextKey !== key) {
        readinessContextKey = key;
        if (annotationReadiness !== "ready") {
          markWaitingForReadiness();
        }
      }
      syncAnnotateModeToPage();
    }
  });

  $effect(() => {
    if (!showBrowserPane) return;
    void activeTab;
    void browser.url;
    void pageView.current?.browser_annotations;
    scheduleSyncMarkers();
    return () => {
      if (syncMarkersTimer !== null) {
        clearTimeout(syncMarkersTimer);
        syncMarkersTimer = null;
      }
    };
  });

  $effect(() => {
    void activeTab;
    untrack(() => staleWrites.cancel());
  });

  $effect(() => {
    if (browser.revealMarkerId !== null) untrack(revealMarker);
  });

  $effect(() => {
    void presentVisible;
    void activeTab;
    schedulePresent();
  });

  $effect(() => {
    void activeTab;
    void browser.url;
    if (showBrowserPane) void syncAnnotateModeToPage();
  });
</script>

<div
  class="flex flex-col h-full w-full bg-bg border-l border-hairline"
  role="region"
  aria-label="Browser view"
>
  <div class="flex items-center gap-1 px-2 py-1.5 border-b border-hairline shrink-0" data-testid="browser-toolbar">
    <button
      type="button"
      class="{iconBtn} text-fg-3 disabled:opacity-40 disabled:hover:bg-transparent"
      onclick={() => void stepPage("back")}
      disabled={!canGoBack}
      title="Back"
      aria-label="Back"
      data-testid="browser-back"
    >
      <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M13 8H3M7 4L3 8l4 4" />
      </svg>
    </button>
    <button
      type="button"
      class="{iconBtn} text-fg-3 disabled:opacity-40 disabled:hover:bg-transparent"
      onclick={() => void stepPage("forward")}
      disabled={!canGoForward}
      title="Forward"
      aria-label="Forward"
      data-testid="browser-forward"
    >
      <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M3 8h10M9 4l4 4-4 4" />
      </svg>
    </button>
    {#if pageLoading}
      <button
        type="button"
        class="{iconBtn} text-fg-3"
        onclick={() => void stepPage("stop")}
        title="Stop loading"
        aria-label="Stop loading"
        data-testid="browser-stop"
      >
        <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
          <path d="M4 4l8 8M12 4l-8 8" />
        </svg>
      </button>
    {:else}
      <button
        type="button"
        class="{iconBtn} text-fg-3 disabled:opacity-40 disabled:hover:bg-transparent"
        onclick={() => void refresh()}
        disabled={!canReload}
        title="Reload page"
        aria-label="Reload page"
        data-testid="browser-reload"
      >
        <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M13.5 8a5.5 5.5 0 1 1-1.8-4.06M13.5 2.5v3h-3" />
        </svg>
      </button>
    {/if}
    <div
      class="relative flex-1 min-w-0 h-[26px] bg-surface rounded-full focus-within:ring-1 focus-within:ring-accent/50"
      data-testid="browser-address"
    >
      <input
        bind:this={urlEl}
        bind:value={urlInput}
        onfocus={() => { urlBarFocused = true; }}
        onblur={() => { urlBarFocused = false; }}
        onkeydown={onUrlKeydown}
        class="absolute inset-0 w-full h-full bg-transparent rounded-full px-3 text-[11px] outline-none mono {urlBarFocused || !urlInput.trim() ? '' : 'text-transparent caret-transparent selection:bg-transparent'}"
        placeholder="http://localhost:5173"
        aria-label="Address"
        title="Use localhost consistently — cookies differ from 127.0.0.1"
      />
      {#if !urlBarFocused && urlInput.trim()}
        <div
          class="absolute inset-0 flex items-center px-3 text-[11px] mono pointer-events-none overflow-hidden whitespace-nowrap"
          data-testid="browser-address-display"
        >
          <span class="truncate min-w-0">
            <span class="text-fg">{addressParts.host}</span><span class="text-muted">{addressParts.rest}</span>
          </span>
        </div>
      {/if}
    </div>
    <button
      type="button"
      class="{iconBtn} text-fg-3 disabled:opacity-40 disabled:hover:bg-transparent"
      onclick={openCurrentExternally}
      disabled={!canOpenExternally}
      title="Open in browser"
      aria-label="Open in browser"
      data-testid="browser-open-external"
    >
      <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M9 2.5h4.5V7M13.5 2.5L7.5 8.5M12 9.5v3a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h3" />
      </svg>
    </button>
    {#if browser.annotateMode}
      <span
        class="text-[10px] px-1.5 py-0.5 rounded font-mono {READINESS_BADGE_CLASS[annotationReadiness]}"
      >
        {annotationReadiness === 'ready' ? 'annotation ready' : annotationReadiness}
      </span>
    {/if}
    <button
      type="button"
      class="{iconBtn} relative text-fg-3"
      onclick={toggleAnnotate}
      aria-pressed={browser.annotateMode}
      title={browser.annotateMode ? "Stop annotating" : "Annotate: click elements on the page to leave a note"}
      aria-label="Annotate"
      data-testid="browser-annotate"
    >
      <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M2.5 3.5a1 1 0 0 1 1-1h9a1 1 0 0 1 1 1v6.5a1 1 0 0 1-1 1H7l-3 2.5V11h-.5a1 1 0 0 1-1-1z" />
      </svg>
      {#if pageAnnotationCount > 0}
        <span
          class="absolute -right-0.5 -top-0.5 min-w-[14px] rounded-full bg-accent px-1 text-center font-mono text-[9px] leading-[14px] text-on-accent"
          data-testid="browser-annotation-count"
        >{pageAnnotationCount}</span>
      {/if}
    </button>
    <button
      type="button"
      class="{iconBtn} text-fg-3 disabled:opacity-40 disabled:hover:bg-transparent"
      onclick={() => copyAnnotationsFor("page")}
      disabled={copyablePageCount === 0}
      title="Copy annotations"
      aria-label="Copy annotations"
      data-testid="browser-copy-annotations"
    >
      <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <rect x="5.5" y="5.5" width="8" height="8" rx="1.5" /><path d="M10.5 5.5v-2a1 1 0 0 0-1-1h-6a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2" />
      </svg>
    </button>
    <button
      type="button"
      class="{iconBtn} text-fg-3"
      onclick={openMenu}
      aria-haspopup="menu"
      title="More actions"
      aria-label="More actions"
      data-testid="browser-more"
    >
      <svg width="14" height="14" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
        <circle cx="3.5" cy="8" r="1.2" /><circle cx="8" cy="8" r="1.2" /><circle cx="12.5" cy="8" r="1.2" />
      </svg>
    </button>
    <button
      type="button"
      class="{iconBtn} text-fg-3"
      onclick={close}
      title="Close browser view"
      aria-label="Close browser view"
      data-testid="browser-close"
    >
      <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
        <path d="M3.5 3.5l9 9M12.5 3.5l-9 9" />
      </svg>
    </button>
  </div>

  {#if paneFailure}
    <div
      class="flex items-center gap-2 px-2 py-1 border-b border-hairline shrink-0 text-xs"
      role="alert"
      data-testid="browser-failure"
    >
      <span class="text-error shrink-0">Could not open</span>
      <span class="mono truncate min-w-0 text-fg-2" title={paneFailure.message}>{paneFailure.url}</span>
      <span class="truncate min-w-0 text-muted">{paneFailure.message}</span>
      <span class="flex-1"></span>
      <button
        type="button"
        class="px-2 py-0.5 rounded bg-hover hover:opacity-80 shrink-0"
        onclick={() => void retryFailure()}
        data-testid="browser-failure-retry"
      >
        Retry
      </button>
      <button
        type="button"
        class="px-2 py-0.5 rounded hover:bg-hover text-muted hover:text-fg shrink-0"
        onclick={openShownFailureExternally}
        data-testid="browser-failure-open"
      >
        Open in browser
      </button>
    </div>
  {:else if popupNotice}
    <div
      class="flex items-center gap-1 px-2 py-1 border-b border-hairline shrink-0 text-xs text-muted truncate"
      role="status"
      data-testid="browser-opened-externally"
    >
      Opened in your browser: <span class="mono truncate min-w-0 text-fg-2">{popupNotice}</span>
    </div>
  {/if}

  <div
    bind:this={browserPaneEl}
    class="relative flex-1 overflow-hidden bg-transparent pointer-events-none"
  >
    {#if !pagesPreserved && hasPage}
      <div
        class="absolute inset-x-0 top-0 z-0 px-3 py-2 text-xs text-muted pointer-events-none"
        data-testid="browser-pages-not-preserved"
      >
        On this platform the page is not kept while a dialog is open; it reloads when the dialog closes.
      </div>
    {/if}

    {#if paneLoading && !shownFailure && browser.url.trim() && browser.url !== BLANK_BROWSER_URL}
      <div
        class="absolute inset-0 z-10 flex items-center justify-center bg-surface/80 text-sm text-muted pointer-events-none"
        aria-live="polite"
      >
        Loading…
      </div>
    {/if}

    {#if annotationReadiness === "unsupported" && browser.annotateMode}
      <div
        class="absolute top-2 left-2 right-2 z-20 rounded border border-warning/50 bg-[color-mix(in_srgb,var(--color-warning)_15%,var(--color-bg))] px-3 py-2 text-xs text-warning pointer-events-auto"
        role="status"
      >
        Annotations need the embedded browser — reload this page or restart Easy Review.
      </div>
    {/if}
  </div>

  {#if browser.annotateMode && activeTab !== null && hasPage}
    <AnnotationStrip tab={activeTab} draft={browser.draft} count={pageAnnotationCount} isolated={browser.inputIsolated} />
  {/if}
</div>
