<script lang="ts">
  import { getNavigator } from "$lib/nav/navigator";
  import { openActiveTab, openRepoHome, openSettings, shownRepoProject, toggleInbox } from "$lib/nav/entryPoints";
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { JOBS } from "$lib/stores/annotationsAdapter";
  import { prListRefreshing } from "$lib/stores/prsAdapter";
  import { resources } from "$lib/stores/resourceStore";
  import { tabsResource } from "$lib/stores/tabsResource.svelte";
  import { commandPalette } from "$lib/stores/commandPalette.svelte";
  import { projectsResource, worktreesResource } from "$lib/stores/projectsResource.svelte";
  import { inboxResource } from "$lib/stores/inboxResource.svelte";
  import AppMark from "$lib/components/AppMark.svelte";
  import InboxPanel from "$lib/components/InboxPanel.svelte";
  import type { BackgroundTask, ProjectView, PrInfo } from "$lib/pageTypes";
  import { invoke } from "@tauri-apps/api/core";
  import {
    buildPrHint,
    createPrPrefetch,
    remoteParts,
    resolvePrOpen,
    saveAlwaysOpenHere,
    shouldReplaceTab,
    yieldForPendingPaint,
  } from "$lib/prOpen";
  import { findPrTab, isPrShownInTab, sidebarPrOpenRequest } from "$lib/sidebarPrOpen";
  import { groupInboxThreads, isThreadUnread } from "$lib/inboxThreads";
  import TabOpenModal from "$lib/components/TabOpenModal.svelte";
  import { destIndexAfterRemove, dropSlot, movedIds } from "$lib/listReorder";
  import { orderedByIds } from "$lib/projectOrder";
  import { orderPrsByStack } from "$lib/prStacks";
  import { sectionOrder, type SidebarSection } from "$lib/stores/sectionOrder.svelte";
  import { prCiState, prNeedsMyReview, projectColorVar, projectMonogram, projectTileInk } from "$lib/sidebarModel";
  import { themeByName } from "$lib/themes";
  import { sessionResource } from "$lib/stores/sessionResource.svelte";
  import { installAppUpdate, type UpdatePhase } from "$lib/appUpdate";

  const nav = getNavigator();

  interface PinnedItem {
    id: string;
    title: string;
    age: string;
  }

  interface Props {
    collapsed?: boolean;
    /** Override pinned items (currently no snapshot field — story-time injection). */
    pinnedOverride?: PinnedItem[];
  }
  const { collapsed = false, pinnedOverride }: Props = $props();

  const snapshot = $derived(pageView.current);
  const theme = $derived(themeByName(sessionResource.theme));
  const worktrees = $derived(worktreesResource.worktrees);
  const projects = $derived<ProjectView[]>(projectsResource.projects);
  const loadingPrList = $derived(prListRefreshing(resources));
  $effect(() => resources.show(JOBS));
  const activeTab = $derived(tabsResource.activeTab);
  // Counted per PR like the Inbox rows (and InboxPanel's badge), so the
  // collapsed rail's badge matches what a click lands on.
  const unreadPrs = $derived(
    collapsed
      ? groupInboxThreads(inboxResource.items, projects).filter(isThreadUnread).length
      : 0,
  );
  const inboxOpen = $derived(nav.current?.to === "inbox");
  const inboxUnread = $derived(unreadPrs > 0 ? `${unreadPrs} unread` : "");
  const inboxTitle = $derived(inboxOpen ? "Close Inbox (Esc)" : ["Inbox", inboxUnread].filter(Boolean).join(" · "));
  const inboxLabel = $derived(inboxOpen ? "Close Inbox" : ["Inbox", inboxUnread].filter(Boolean).join(", "));
  const appVersion = $derived(sessionResource.appVersion);

  const updateAvailable = $derived(sessionResource.update?.update_available ?? false);
  const latestVersion = $derived(sessionResource.update?.latest ?? null);
  const releaseUrl = $derived(sessionResource.update?.release_url ?? null);

  $effect(() => {
    // Offline / rate-limit: the pill stays hidden.
    sessionResource.checkUpdate().catch(() => {});
  });

  let updatePhase = $state<UpdatePhase>({ kind: "idle" });
  const updateBusy = $derived(
    updatePhase.kind === "checking" ||
      updatePhase.kind === "downloading" ||
      updatePhase.kind === "installing",
  );
  const updateLabel = $derived.by(() => {
    switch (updatePhase.kind) {
      case "checking":
        return "Checking…";
      case "downloading":
        return updatePhase.percent === null
          ? "Downloading…"
          : `Downloading… ${updatePhase.percent}%`;
      case "installing":
        return "Installing…";
      case "failed":
        return "Update failed — open release";
      default:
        return latestVersion ? `Update to v${latestVersion}` : "Update available";
    }
  });

  async function startUpdate() {
    if (updateBusy) return;
    if (updatePhase.kind === "failed") {
      await openUpdateRelease();
      return;
    }
    const handled = await installAppUpdate((phase) => {
      updatePhase = phase;
    });
    if (!handled) await openUpdateRelease();
  }

  async function openUpdateRelease() {
    const url =
      releaseUrl ??
      (latestVersion
        ? `https://github.com/VilfredSikker/easy-review/releases/tag/v${latestVersion}`
        : "https://github.com/VilfredSikker/easy-review/releases/latest");
    try {
      await invoke("open_url_in_browser", { url });
    } catch {
      // ignore
    }
  }

  function projectFromPath(path: string): string {
    const segments = path.split("/").filter(Boolean);
    return segments[segments.length - 2] ?? segments[segments.length - 1] ?? "project";
  }

  const currentWorktree = $derived(worktrees.find((w) => w.is_current));
  const fallbackProjectName = $derived(
    currentWorktree ? projectFromPath(currentWorktree.path) : "current",
  );

  const pinned = $derived<PinnedItem[]>(pinnedOverride ?? []);
  let expandedProject = $state<string | null>(null);
  let pendingBranchKey = $state<string | null>(null);
  let pendingPrKey = $state<string | null>(null);
  let triagingPrKey = $state<string | null>(null);
  let triagingBranchKey = $state<string | null>(null);
  let syncingPrKey = $state<string | null>(null);
  let syncingBranchKey = $state<string | null>(null);
  let prRevealCountByProject = $state<Record<string, number>>({});
  let prSavedRevealCountByProject = $state<Record<string, number>>({});
  let prRecentRevealCountByProject = $state<Record<string, number>>({});
  let prMergedRevealCountByProject = $state<Record<string, number>>({});
  let sidebarSearch = $state("");
  let projectMenuOpen = $state<string | null>(null);
  interface MenuAnchor {
    right: number;
    top: number;
    bottom: number;
  }
  let projectMenuAnchor = $state<MenuAnchor | null>(null);
  let projectMenuFlip = $state(false);
  let branchPickerAnchor = $state<MenuAnchor | null>(null);
  let branchPickerFlip = $state(false);

  const PROJECT_MENU_EST_HEIGHT = 200;
  const _BRANCH_PICKER_EST_HEIGHT = 256;
  const ROW_MENU_EST_HEIGHT = 176;
  /** Settings footer + gap — keep menus above it when flipping. */
  const SIDEBAR_FOOTER_RESERVE_PX = 52;
  let syncingProject = $state<string | null>(null);
  let pendingDeleteProjectId = $state<string | null>(null);
  let pendingDeleteTimer: ReturnType<typeof setTimeout> | null = null;

  // Project-row drag reorder. `dragFrom` is the source index in the displayed
  // list (search disables drag). `dropAt` is the insertion gap (0..=len).
  // `pendingOrder` is an optimistic id list until `reorder_projects` returns.
  let dragFrom = $state<number | null>(null);
  let dropAt = $state<number | null>(null);
  let pendingOrder = $state<string[] | null>(null);

  // Section drag reorder. `sectionDragFrom` is the source index in
  // `sectionOrder.order`. `sectionDropAt` is the insertion gap (0..=len).
  let sectionDragFrom = $state<number | null>(null);
  let sectionDropAt = $state<number | null>(null);

  const sidebarSearchNeedle = $derived(sidebarSearch.trim().toLowerCase());
  const searchActive = $derived(sidebarSearchNeedle.length > 0);
  const canReorder = $derived(!searchActive && projects.length > 1);
  const matchesSearch = (v: string): boolean => v.toLowerCase().includes(sidebarSearchNeedle);
  const filteredProjects = $derived(
    !sidebarSearchNeedle
      ? projects
      : projects.filter((project) => {
          if (matchesSearch(project.name)) return true;
          if (project.local_branches.some((br) => matchesSearch(br.name))) return true;
          if (project.saved_prs?.some((pr) => matchesSearch(pr.title) || String(pr.number).includes(sidebarSearchNeedle))) return true;
          if (project.my_prs.some((pr) => matchesSearch(pr.title) || String(pr.number).includes(sidebarSearchNeedle))) return true;
          if (project.prs_to_review.some((pr) => matchesSearch(pr.title) || String(pr.number).includes(sidebarSearchNeedle))) return true;
          if (project.recent_prs?.some((pr) => matchesSearch(pr.title) || String(pr.number).includes(sidebarSearchNeedle))) return true;
          if (project.recently_merged.some((pr) => matchesSearch(pr.title) || String(pr.number).includes(sidebarSearchNeedle))) return true;
          return false;
        }),
  );
  const displayProjects = $derived(
    !pendingOrder || searchActive ? filteredProjects : orderedByIds(filteredProjects, pendingOrder),
  );

  let addingTo = $state<string | null>(null);
  let availableBranches = $state<string[]>([]);
  let pickerLoading = $state(false);

  function anchorFromButton(btn: HTMLElement, estimatedMenuHeight: number): { anchor: MenuAnchor; flip: boolean } {
    const rect = btn.getBoundingClientRect();
    const spaceBelow = window.innerHeight - rect.bottom - SIDEBAR_FOOTER_RESERVE_PX;
    return {
      anchor: {
        right: window.innerWidth - rect.right,
        top: rect.top,
        bottom: rect.bottom,
      },
      flip: spaceBelow < estimatedMenuHeight,
    };
  }

  function floatingMenuStyle(anchor: MenuAnchor, flip: boolean): string {
    const gap = 4;
    if (flip) {
      return `right:${anchor.right}px;bottom:${window.innerHeight - anchor.top + gap}px`;
    }
    return `right:${anchor.right}px;top:${anchor.bottom + gap}px`;
  }

  async function openBranchPicker(
    projectId: string,
    anchor?: MenuAnchor | null,
    flip = false,
  ) {
    if (addingTo === projectId) {
      addingTo = null;
      branchPickerAnchor = null;
      return;
    }
    addingTo = projectId;
    branchPickerAnchor = anchor ?? null;
    branchPickerFlip = flip;
    pickerLoading = true;
    try {
      availableBranches = await projectsResource.availableBranches(projectId);
    } catch (err) {
      app.pushLog("error", "list_available_branches", (err as { message?: string }).message ?? String(err));
      availableBranches = [];
    } finally {
      pickerLoading = false;
    }
  }

  async function pickBranch(projectId: string, name: string) {
    await projectsResource.addTrackedBranch(projectId, name);
    addingTo = null;
  }

  function closeBranchPicker() {
    addingTo = null;
    branchPickerAnchor = null;
  }

  function projectBadge(p: ProjectView): number {
    return p.local_branches.length + p.my_prs.length + p.prs_to_review.length + (p.recent_prs?.length ?? 0) + p.recently_merged.length;
  }

  function formatCacheAge(ms?: number | null): string {
    if (ms == null || ms < 0) return "";
    const mins = Math.floor(ms / 60_000);
    if (mins < 1) return "<1m";
    if (mins < 60) return `${mins}m`;
    const hrs = Math.floor(mins / 60);
    return `${hrs}h`;
  }

  const CI_DOT = {
    ok: { cls: "bg-add-fg", title: "CI passing" },
    fail: { cls: "bg-del-fg", title: "CI failing" },
    pend: { cls: "bg-warning", title: "CI running" },
  } as const;

  function ciDot(pr: PrInfo) {
    const ci = prCiState(pr);
    return ci ? CI_DOT[ci] : null;
  }

  function trackerClass(merged: boolean, active: boolean): string {
    if (merged) return "bg-periwinkle";
    if (active) return "bg-question shadow-[0_0_0_3px_color-mix(in_srgb,var(--color-question)_20%,transparent)]";
    return "bg-ink-500";
  }

  function prIconColor(pr: PrInfo): string {
    if (pr.state === "MERGED") return "text-periwinkle";
    if (pr.state === "CLOSED") return "text-del-fg";
    if (pr.review_decision === "CHANGES_REQUESTED") return "text-del-fg";
    if (pr.review_decision === "APPROVED") return "text-add-fg";
    if (pr.is_draft) return "text-muted";
    return "text-fg-3";
  }

  const hasExpandedProject = $derived(
    !sidebarSearchNeedle && expandedProject !== null,
  );

  function isProjectOpen(p: ProjectView): boolean {
    if (sidebarSearchNeedle) return true;
    return expandedProject === p.id;
  }

  function collapseAllProjects() {
    expandedProject = null;
  }

  function visibleBranches(project: ProjectView) {
    return searchActive ? project.local_branches.filter((br) => matchesSearch(br.name)) : project.local_branches;
  }

  function visibleSavedPrs(project: ProjectView) {
    const list = project.saved_prs ?? [];
    return searchActive
      ? list.filter((pr) => matchesSearch(pr.title) || String(pr.number).includes(sidebarSearchNeedle))
      : list;
  }

  function visibleRecentPrs(project: ProjectView) {
    const list = project.recent_prs ?? [];
    return searchActive
      ? list.filter((pr) => matchesSearch(pr.title) || String(pr.number).includes(sidebarSearchNeedle))
      : list;
  }

  function visibleMyPrs(project: ProjectView) {
    return searchActive
      ? project.my_prs.filter((pr) => matchesSearch(pr.title) || String(pr.number).includes(sidebarSearchNeedle))
      : project.my_prs;
  }

  function visibleToReviewPrs(project: ProjectView) {
    const base = project.prs_to_review.filter((pr) => pr.state === "OPEN");
    return searchActive
      ? base.filter((pr) => matchesSearch(pr.title) || String(pr.number).includes(sidebarSearchNeedle))
      : base;
  }

  function visibleRecentlyMergedPrs(project: ProjectView) {
    return searchActive
      ? project.recently_merged.filter((pr) => matchesSearch(pr.title) || String(pr.number).includes(sidebarSearchNeedle))
      : project.recently_merged;
  }

  let sectionCollapsed = $state<Record<string, boolean>>({});

  const sectionMeta: Record<SidebarSection, { label: string; loading?: boolean }> = {
    saved: { label: "Saved" },
    tracked: { label: "Tracked" },
    my_prs: { label: "My PRs", loading: true },
    to_review: { label: "To Review", loading: true },
    recent: { label: "Recent" },
    recently_merged: { label: "Recently Merged", loading: true },
  };

  function sectionCollapseKey(projectId: string, section: SidebarSection): string {
    return `${projectId}:${section}`;
  }

  function isSectionOpen(projectId: string, section: SidebarSection): boolean {
    if (searchActive) return true;
    return !sectionCollapsed[sectionCollapseKey(projectId, section)];
  }

  function toggleSection(projectId: string, section: SidebarSection) {
    const key = sectionCollapseKey(projectId, section);
    sectionCollapsed = { ...sectionCollapsed, [key]: !sectionCollapsed[key] };
  }

  function toggleProject(p: ProjectView) {
    expandedProject = expandedProject === p.id ? null : p.id;
  }

  function handleProjectDragStart(e: DragEvent, idx: number) {
    if (!canReorder) {
      e.preventDefault();
      return;
    }
    dragFrom = idx;
    if (e.dataTransfer) {
      e.dataTransfer.effectAllowed = "move";
      e.dataTransfer.setData("text/plain", String(idx));
    }
  }

  function dropSlotFor(e: DragEvent, idx: number, el: HTMLElement): number {
    const rect = el.getBoundingClientRect();
    return dropSlot(e.clientY, rect.top, rect.height, idx);
  }

  function handleProjectDragOver(e: DragEvent, idx: number) {
    if (dragFrom === null) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
    dropAt = dropSlotFor(e, idx, e.currentTarget as HTMLElement);
  }

  function handleProjectAfterDragOver(e: DragEvent, idx: number) {
    if (dragFrom === null) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
    dropAt = idx + 1;
  }

  function handleProjectDrop(e: DragEvent, idx: number) {
    if (dragFrom === null) return;
    e.preventDefault();
    const slot = dropSlotFor(e, idx, e.currentTarget as HTMLElement);
    void commitProjectDrop(slot);
  }

  function handleProjectDropAtSlot(e: DragEvent, slot: number) {
    if (dragFrom === null) return;
    e.preventDefault();
    void commitProjectDrop(slot);
  }

  async function commitProjectDrop(slot: number) {
    if (dragFrom === null) return;
    const fromIdx = dragFrom;
    const toIdx = destIndexAfterRemove(fromIdx, slot);
    dragFrom = null;
    dropAt = null;
    if (toIdx === fromIdx) return;
    const orderedIds = movedIds(
      displayProjects.map((p) => p.id),
      fromIdx,
      toIdx,
    );
    pendingOrder = orderedIds;
    try {
      await projectsResource.reorder(orderedIds);
    } finally {
      pendingOrder = null;
    }
  }

  function handleProjectDragEnd() {
    dragFrom = null;
    dropAt = null;
  }

  function handleSectionDragStart(e: DragEvent, idx: number) {
    if (sectionOrder.order.length < 2) {
      e.preventDefault();
      return;
    }
    sectionDragFrom = idx;
    if (e.dataTransfer) {
      e.dataTransfer.effectAllowed = "move";
      e.dataTransfer.setData("text/plain", String(idx));
    }
  }

  function handleSectionDragOver(e: DragEvent, idx: number) {
    if (sectionDragFrom === null) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
    sectionDropAt = idx;
  }

  function handleSectionDrop(e: DragEvent, idx: number) {
    if (sectionDragFrom === null) return;
    e.preventDefault();
    void commitSectionDrop(idx);
  }

  function handleSectionDragEnd() {
    sectionDragFrom = null;
    sectionDropAt = null;
  }

  async function commitSectionDrop(slot: number) {
    if (sectionDragFrom === null) return;
    const fromIdx = sectionDragFrom;
    const toIdx = destIndexAfterRemove(fromIdx, slot);
    sectionDragFrom = null;
    sectionDropAt = null;
    if (toIdx === fromIdx) return;
    const ordered = movedIds(sectionOrder.order, fromIdx, toIdx);
    sectionOrder.set(ordered);
  }

  async function deleteProject(project: ProjectView) {
    if (pendingDeleteProjectId !== project.id) {
      pendingDeleteProjectId = project.id;
      if (pendingDeleteTimer) clearTimeout(pendingDeleteTimer);
      pendingDeleteTimer = setTimeout(() => {
        pendingDeleteProjectId = null;
        pendingDeleteTimer = null;
      }, 3000);
      return;
    }
    if (pendingDeleteTimer) {
      clearTimeout(pendingDeleteTimer);
      pendingDeleteTimer = null;
    }
    pendingDeleteProjectId = null;
    projectMenuOpen = null;
    addingTo = null;
    await projectsResource.deleteProject(project.id);
  }

  async function syncProject(project: ProjectView) {
    projectMenuOpen = null;
    syncingProject = project.id;
    try {
      await projectsResource.refreshProjectPrList(project.id);
    } finally {
      syncingProject = null;
    }
  }

  function isBranchTriageRunning(project: ProjectView, branchName: string): boolean {
    return (snapshot?.background_tasks ?? []).some(
      (t: BackgroundTask) =>
        t.kind === "triage" &&
        t.status === "running" &&
        t.repo_root === project.root_path &&
        t.branch_label === branchName &&
        (t.pr_number == null || t.pr_number === undefined),
    );
  }

  function isPrTriageRunning(project: ProjectView, prNumber: number): boolean {
    return (snapshot?.background_tasks ?? []).some(
      (t: BackgroundTask) =>
        t.kind === "triage" &&
        t.status === "running" &&
        t.pr_number === prNumber &&
        (t.remote_repo === project.remote || t.repo_root === project.root_path),
    );
  }

  async function runPrTriage(project: ProjectView, pr: PrInfo) {
    const key = `${project.id}:${pr.number}`;
    if (triagingPrKey === key) return;
    triagingPrKey = key;
    try {
      await app.cmd("run_pr_triage", { projectId: project.id, prNumber: pr.number });
    } finally {
      if (triagingPrKey === key) triagingPrKey = null;
    }
  }

  async function runBranchTriage(project: ProjectView, name: string) {
    const key = `${project.id}:${name}`;
    if (triagingBranchKey === key) return;
    triagingBranchKey = key;
    try {
      await app.cmd("run_branch_triage", { projectId: project.id, branch: name });
    } finally {
      if (triagingBranchKey === key) triagingBranchKey = null;
    }
  }

  // Row action menu — one "..." trigger per PR/branch row, hoisted dropdown.
  type RowActionMenu =
    | {
        kind: "pr";
        project: ProjectView;
        pr: PrInfo;
        anchor: MenuAnchor;
        flip: boolean;
      }
    | {
        kind: "branch";
        project: ProjectView;
        branch: string;
        isActiveView: boolean;
        isCurrent: boolean;
        anchor: MenuAnchor;
        flip: boolean;
      };
  let rowActionMenu = $state<RowActionMenu | null>(null);

  function closeRowActionMenu() {
    rowActionMenu = null;
  }

  function isPrRowMenuOpen(projectId: string, prNumber: number): boolean {
    return (
      rowActionMenu?.kind === "pr" &&
      rowActionMenu.project.id === projectId &&
      rowActionMenu.pr.number === prNumber
    );
  }

  function isBranchRowMenuOpen(projectId: string, branch: string): boolean {
    return (
      rowActionMenu?.kind === "branch" &&
      rowActionMenu.project.id === projectId &&
      rowActionMenu.branch === branch
    );
  }

  function openPrRowMenu(project: ProjectView, pr: PrInfo, e: MouseEvent) {
    e.stopPropagation();
    closeProjectMenu();
    if (isPrRowMenuOpen(project.id, pr.number)) {
      closeRowActionMenu();
      return;
    }
    const btn = e.currentTarget as HTMLElement;
    const { anchor, flip } = anchorFromButton(btn, ROW_MENU_EST_HEIGHT);
    rowActionMenu = { kind: "pr", project, pr, anchor, flip };
  }

  function openBranchRowMenu(
    project: ProjectView,
    branch: string,
    isActiveView: boolean,
    isCurrent: boolean,
    e: MouseEvent,
  ) {
    e.stopPropagation();
    closeProjectMenu();
    if (isBranchRowMenuOpen(project.id, branch)) {
      closeRowActionMenu();
      return;
    }
    // Sync is always available for a branch row; Triage needs a remote; Remove
    // only shows for non-current, non-active branches.
    const itemCount =
      1 + (project.remote ? 1 : 0) + (!isCurrent && !isActiveView ? 1 : 0);
    if (itemCount === 0) return;
    const btn = e.currentTarget as HTMLElement;
    const { anchor, flip } = anchorFromButton(btn, itemCount * 32 + 8);
    rowActionMenu = {
      kind: "branch",
      project,
      branch,
      isActiveView,
      isCurrent,
      anchor,
      flip,
    };
  }

  async function triagePrFromMenu(project: ProjectView, pr: PrInfo) {
    closeRowActionMenu();
    await runPrTriage(project, pr);
  }

  async function triageBranchFromMenu(project: ProjectView, name: string) {
    closeRowActionMenu();
    await runBranchTriage(project, name);
  }

  function removeBranchFromMenu(projectId: string, name: string) {
    closeRowActionMenu();
    void projectsResource.removeTrackedBranch(projectId, name);
  }

  function isPrPinned(project: ProjectView, prNumber: number): boolean {
    return (project.saved_prs ?? []).some((p) => p.number === prNumber);
  }

  function isPrIgnored(project: ProjectView, prNumber: number): boolean {
    return (project.dismissed_prs ?? []).includes(prNumber);
  }

  function togglePinPr(project: ProjectView, pr: PrInfo) {
    closeRowActionMenu();
    if (isPrPinned(project, pr.number)) {
      void projectsResource.unsavePr(project.id, pr.number);
    } else {
      void projectsResource.savePr(project.id, pr.number, pr.title);
    }
  }

  async function syncPr(project: ProjectView, pr: PrInfo) {
    closeRowActionMenu();
    const key = `${project.id}:${pr.number}`;
    if (syncingPrKey === key) return;
    syncingPrKey = key;
    try {
      await app.cmd("sync_pr", { projectId: project.id, prNumber: pr.number });
    } finally {
      if (syncingPrKey === key) syncingPrKey = null;
    }
  }

  async function syncBranch(project: ProjectView, name: string) {
    closeRowActionMenu();
    const key = `${project.id}:${name}`;
    if (syncingBranchKey === key) return;
    syncingBranchKey = key;
    try {
      await app.cmd("sync_branch", { projectId: project.id, branch: name });
    } finally {
      if (syncingBranchKey === key) syncingBranchKey = null;
    }
  }

  function toggleIgnorePr(project: ProjectView, pr: PrInfo) {
    closeRowActionMenu();
    if (isPrIgnored(project, pr.number)) {
      void projectsResource.undismissPr(project.id, pr.number);
    } else {
      void projectsResource.dismissPr(project.id, pr.number);
    }
  }

  function openProjectMenu(projectId: string, e: MouseEvent) {
    e.stopPropagation();
    closeRowActionMenu();
    if (projectMenuOpen === projectId) {
      closeProjectMenu();
      return;
    }
    const btn = e.currentTarget as HTMLElement;
    const { anchor, flip } = anchorFromButton(btn, PROJECT_MENU_EST_HEIGHT);
    projectMenuAnchor = anchor;
    projectMenuFlip = flip;
    projectMenuOpen = projectId;
  }

  function showRepoHome(projectId: string) {
    app.showEmptyState = false;
    void openRepoHome(nav, projectId);
  }

  function closeProjectMenu() {
    projectMenuOpen = null;
    projectMenuAnchor = null;
  }

  const { schedulePrPrefetch, scheduleRemotePrPrefetch, cancelPrPrefetch } = createPrPrefetch();

  const onRepoHome = $derived(shownRepoProject(nav.current) !== null);

  async function leaveInboxFor(open: () => Promise<void>, alreadyShown = false): Promise<void> {
    const before = tabsResource.activeKey;
    await open();
    const landed = alreadyShown || tabsResource.activeKey !== before;
    const route = nav.current?.to;
    if (landed && (route === "inbox" || route === "repo")) await openActiveTab(nav);
  }

  const opening = $derived(pendingPrKey !== null || pendingBranchKey !== null);

  function isBranchShown(project: ProjectView, name: string): boolean {
    return activeTab?.branch === name && activeTab?.repo_root === project.root_path;
  }

  async function openBranch(project: ProjectView, name: string, e: MouseEvent) {
    const projectId = project.id;
    if (opening) return;
    if (onRepoHome && isBranchShown(project, name)) {
      await openActiveTab(nav);
      return;
    }
    const branchKey = `${projectId}:${name}`;
    pendingBranchKey = branchKey;
    try {
      await yieldForPendingPaint();
      await leaveInboxFor(() =>
        app.cmd("open_local_branch", {
          projectId,
          name,
          replace: shouldReplaceTab(e),
        }),
      );
    } finally {
      if (pendingBranchKey === branchKey) pendingBranchKey = null;
    }
  }

  let pendingPrOpen = $state<{ project: ProjectView; prNumber: number; hint?: PrInfo } | null>(null);

  /** A PR click asks "new tab or here?" (P1C's modal) unless the click already
   *  said (⌘/middle-click), the reader opted out, the PR is open in a tab, or
   *  there is no tab to replace. */
  async function openPr(project: ProjectView, prNumber: number, headRef: string, e: MouseEvent, hint?: PrInfo) {
    // Clear any pending hover-prefetch timer for this PR — the click supersedes it.
    cancelPrPrefetch(project.id, prNumber);
    if (opening) return;
    if (onRepoHome && isPrShownInTab(project, { number: prNumber, head_ref: headRef }, activeTab)) {
      await openActiveTab(nav);
      return;
    }
    const tabs = tabsResource.tabs;
    const existing = findPrTab(project, prNumber, tabs);
    const existingRow = existing && onRepoHome ? tabsResource.rowAt(existing.idx) : null;
    if (existingRow) {
      await nav.go(nav.tabRoute(existingRow));
      return;
    }
    if (existing) {
      await leaveInboxFor(async () => {
        if (!existing.is_active) await app.cmd("select_tab", { idx: existing.idx });
      }, true);
      return;
    }
    const choice = tabs.length === 0 ? "replace" : resolvePrOpen(e);
    if (choice === "ask") {
      pendingPrOpen = { project, prNumber, hint };
      return;
    }
    await openPrIn(project, prNumber, choice === "replace", hint);
  }

  const prOpenRequest = $derived.by(() => {
    const p = pendingPrOpen;
    if (!p) return null;
    const pr = p.hint ?? { number: p.prNumber, title: `Pull request #${p.prNumber}`, author: "", updated_at: "", state: "OPEN" as const, is_draft: false };
    return sidebarPrOpenRequest(p.project, pr);
  });

  function choosePrOpen(newTab: boolean, remember: boolean) {
    const p = pendingPrOpen;
    pendingPrOpen = null;
    if (remember) saveAlwaysOpenHere(true);
    if (p) void openPrIn(p.project, p.prNumber, !newTab, p.hint);
  }

  async function openPrIn(project: ProjectView, prNumber: number, replace: boolean, hint?: PrInfo) {
    const projectId = project.id;
    const prKey = `${projectId}:${prNumber}`;
    if (opening) return;
    pendingPrKey = prKey;
    try {
      await yieldForPendingPaint();
      const parts = project.remote_only ? remoteParts(project) : null;
      if (project.remote_only && !parts) return;
      await leaveInboxFor(() =>
        parts
          ? app.cmd("open_remote_pr", { owner: parts.owner, repo: parts.repo, number: prNumber, replace })
          : app.cmd("open_pr_review", { projectId, prNumber, replace, hint: hint ? buildPrHint(hint) : undefined }),
      );
    } finally {
      if (pendingPrKey === prKey) pendingPrKey = null;
    }
  }

  function revealCount(map: Record<string, number>, projectId: string): number {
    return map[projectId] ?? 5;
  }

  function revealMore(map: Record<string, number>, projectId: string): Record<string, number> {
    return { ...map, [projectId]: revealCount(map, projectId) + 5 };
  }

</script>

{#if collapsed}
  <aside class="w-11 bg-surface border-r border-hairline shrink-0 flex flex-col items-center py-3 gap-2 transition-[width] duration-200">
    <button type="button"
      onclick={() => app.togglePanel("left")}
      title="Expand sidebar"
      aria-label="Expand left sidebar"
      class="w-7 h-7 rounded hover:bg-hover flex items-center justify-center text-fg-3"
    >
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="9 18 15 12 9 6"/></svg>
    </button>
    <button type="button"
      onclick={() => (app.showEmptyState = true)}
      title="New review"
      aria-label="New review"
      class="w-7 h-7 rounded hover:bg-hover flex items-center justify-center text-fg-3"
    >
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 5v14M5 12h14"/></svg>
    </button>
    <button type="button" title="Search (⌘K)" aria-label="Search" onclick={() => commandPalette.show()} class="w-7 h-7 rounded hover:bg-hover flex items-center justify-center text-fg-3">
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="11" cy="11" r="7"/><path d="m21 21-4.3-4.3"/></svg>
    </button>
    <button
      type="button"
      title={inboxTitle}
      aria-label={inboxLabel}
      aria-current={inboxOpen ? "page" : undefined}
      onclick={() => void toggleInbox(nav)}
      class="relative w-7 h-7 rounded flex items-center justify-center {inboxOpen ? 'bg-hover text-fg' : 'text-fg-3 hover:bg-hover'}"
    >
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M22 12h-6l-2 3h-4l-2-3H2"/><path d="M5.45 5.11L2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/></svg>
      {#if unreadPrs > 0}
        <span class="absolute -top-0.5 -right-1 min-w-[14px] h-[14px] px-[3px] rounded-full bg-accent text-on-accent font-mono text-[9px] leading-[14px] text-center">{unreadPrs > 99 ? "99+" : unreadPrs}</span>
      {/if}
    </button>
    <div class="h-px w-5 bg-hairline my-1"></div>
    <button type="button" title={fallbackProjectName} aria-label={fallbackProjectName} class="w-7 h-7 rounded bg-hover flex items-center justify-center text-accent">
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>
    </button>
    <div class="mt-auto flex flex-col items-center gap-1 pb-0.5">
      {#if updateAvailable}
        <button
          type="button"
          title={updateLabel}
          aria-label={updateLabel}
          disabled={updateBusy}
          onclick={startUpdate}
          class="w-2 h-2 rounded-full bg-accent shrink-0"
        ></button>
      {/if}
      <button type="button" title="Settings" aria-label="Settings" onclick={() => void openSettings(nav)} class="w-7 h-7 rounded flex items-center justify-center hover:bg-hover"><AppMark size={24} /></button>
    </div>
  </aside>
{:else}

<aside class="w-[284px] bg-surface border-r border-hairline shrink-0 flex flex-col h-full overflow-hidden transition-[width] duration-200">
  <!-- Scrollable content; Settings footer is fixed at bottom outside this wrapper. -->
  <div class="flex-1 overflow-y-auto min-h-0">
  <div class="px-2 pt-2 pb-2 space-y-0.5">
    <button type="button"
      onclick={() => (app.showEmptyState = true)}
      class="w-full flex items-center gap-2 px-2 py-1.5 rounded-md hover:bg-hover text-[12px] text-fg-2"
    >
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 5v14M5 12h14"/></svg>
      <span>New review</span>
    </button>
    <button type="button"
      onclick={() => { document.querySelector<HTMLInputElement>('[data-left-sidebar-search-input]')?.focus(); }}
      class="w-full flex items-center gap-2 px-2 py-1.5 rounded-md hover:bg-hover text-[12px] text-fg-3"
    >
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="11" cy="11" r="7"/><path d="m21 21-4.3-4.3"/></svg>
      <span>Search</span>
      <span class="kbd ml-auto">⌘P</span>
    </button>
    <div class="px-2 pt-1">
      <input
        data-left-sidebar-search-input
        value={sidebarSearch}
        oninput={(e) => (sidebarSearch = (e.currentTarget as HTMLInputElement).value)}
        class="w-full bg-surface border border-hairline rounded-md px-2 py-1.5 text-[12px] text-fg-2 placeholder:text-muted outline-none"
        placeholder="Search projects, branches, PRs…"
      />
    </div>
  </div>

  {#if pinned.length > 0}
    <div class="px-2 pt-2 pb-2">
      <div class="text-[10px] font-semibold uppercase tracking-[0.06em] text-muted mb-1 px-2">Pinned</div>
      <div class="space-y-0.5">
        {#each pinned as item (item.id)}
          <div class="flex items-center gap-2 px-2 py-1.5 rounded-md hover:bg-hover text-[12px] text-fg-2">
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" class="text-accent"><path d="M12 17v5M9 10.76V19l3 2 3-2v-8.24"/><path d="M3 7l9-5 9 5"/></svg>
            <span class="truncate">{item.title}</span>
            <span class="font-mono text-[10px] text-muted ml-auto">{item.age}</span>
          </div>
        {/each}
      </div>
    </div>
  {/if}

  <InboxPanel />

  <div class="px-2 pt-3 pb-2">
    <div class="flex items-center px-2 mb-1.5 gap-1">
      <span class="text-[10px] font-semibold uppercase tracking-[0.06em] text-muted">Projects</span>
      <div class="ml-auto flex items-center gap-1">
        <button
          type="button"
          onclick={collapseAllProjects}
          disabled={!hasExpandedProject}
          title="Collapse all projects"
          aria-label="Collapse all projects"
          class="text-muted hover:text-fg disabled:opacity-30 disabled:cursor-not-allowed"
        >
          <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5">
            <path d="m7 15 5 5 5-5"/>
            <path d="m7 9 5-5 5 5"/>
          </svg>
        </button>
        <button
          type="button"
          onclick={() => app.cmd("open_worktree", {})}
          title="Add project"
          aria-label="Add project"
          class="text-muted hover:text-fg"
        >
          <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5">
            <path d="M12 5v14M5 12h14"/>
          </svg>
        </button>
        <button
          type="button"
          onclick={() => projectsResource.refreshPrList()}
          disabled={loadingPrList}
          title="Refresh PR list"
          aria-label="Refresh PR list"
          class="text-muted hover:text-fg disabled:opacity-40 disabled:cursor-not-allowed"
        >
        <svg
          width="11"
          height="11"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="2.5"
          class={loadingPrList ? "animate-spin" : ""}
        >
          <path d="M21 12a9 9 0 1 1-9-9 9 9 0 0 1 7.8 4.5"/>
          <polyline points="21 3 21 8 16 8"/>
        </svg>
        </button>
      </div>
    </div>
    <div class="space-y-0.5">
      {#if filteredProjects.length > 0}
        {#each displayProjects as project, i (project.id)}
          {@const badge = projectBadge(project)}
          {@const open = isProjectOpen(project)}
          {@const atHome = shownRepoProject(nav.current) === project.id}
          <div class="group relative {dragFrom === i ? 'opacity-50' : ''}">
            {#if dragFrom !== null && dropAt === i}
              <div class="absolute -top-px left-2 right-2 h-0.5 bg-accent rounded-full z-10" aria-hidden="true"></div>
            {/if}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div
              class="flex items-center"
              ondragover={(e) => handleProjectDragOver(e, i)}
              ondrop={(e) => handleProjectDrop(e, i)}
            >
              <button
                type="button"
                draggable={canReorder}
                onclick={() => toggleProject(project)}
                ondragstart={(e) => handleProjectDragStart(e, i)}
                ondragend={handleProjectDragEnd}
                title={canReorder ? "Drag to reorder" : undefined}
                class="flex-1 flex items-center gap-1.5 px-2 py-1.5 rounded-md hover:bg-hover text-[12px] text-left {project.is_active ? 'text-fg-2' : 'text-fg-3'} min-w-0 {canReorder ? 'dnd-source cursor-grab active:cursor-grabbing' : ''}"
              >
                <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="shrink-0 text-muted transition-transform {open ? '' : '-rotate-90'}">
                  <path d="M6 9l6 6 6-6"/>
                </svg>
                <!-- Monogram tile: colour is a hash of the name so it survives reorder and search. -->
                <span
                  class="w-4 h-4 rounded-[4px] grid place-items-center text-[9.5px] font-bold shrink-0"
                  style="background:{projectColorVar(project.name)};color:{projectTileInk(theme, project.name)}"
                  aria-hidden="true"
                >{projectMonogram(project.name)}</span>
                <span class="truncate font-semibold text-[12.5px]">{project.name}</span>
                {#if badge > 0}
                  <span class="font-mono text-[10px] text-muted ml-auto shrink-0">{badge}</span>
                {/if}
              </button>
              <button
                type="button"
                onclick={(e) => openProjectMenu(project.id, e)}
                title="More options"
                aria-label="More options for {project.name}"
                class="w-6 h-6 rounded flex items-center justify-center text-muted hover:text-fg hover:bg-hover opacity-0 group-hover:opacity-100 transition-opacity shrink-0 mr-1"
              >
                <svg width="13" height="13" viewBox="0 0 24 24" fill="currentColor" class="shrink-0">
                  <circle cx="12" cy="5" r="1.5"/>
                  <circle cx="12" cy="12" r="1.5"/>
                  <circle cx="12" cy="19" r="1.5"/>
                </svg>
              </button>
            </div>

            <!-- 3-dot dropdown menu — matches new-tab menu pattern -->
            {#if projectMenuOpen === project.id && projectMenuAnchor}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="fixed inset-0 z-40" onclick={closeProjectMenu}></div>
              <div
                class="fixed z-50 bg-ink-800 border border-hairline rounded shadow-xl w-36 py-1"
                style={floatingMenuStyle(projectMenuAnchor, projectMenuFlip)}
              >
                <button
                  type="button"
                  onclick={() => {
                    closeProjectMenu();
                    showRepoHome(project.id);
                  }}
                  class="w-full text-left px-3 py-1.5 text-[12px] text-ink-100 hover:bg-ink-700 flex items-center gap-2"
                >
                  <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" class="shrink-0 text-muted" aria-hidden="true"><path d="M3 10.5 12 3l9 7.5M5 9v11h14V9"/></svg>
                  Repo home
                </button>
                {#if !project.remote_only}
                  <button
                    type="button"
                    onclick={() => {
                      const anchor = projectMenuAnchor;
                      const flip = projectMenuFlip;
                      closeProjectMenu();
                      void openBranchPicker(project.id, anchor, flip);
                    }}
                    class="w-full text-left px-3 py-1.5 text-[12px] text-ink-100 hover:bg-ink-700 flex items-center gap-2"
                  >
                    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" class="shrink-0 text-muted"><path d="M12 5v14M5 12h14"/></svg>
                    New
                  </button>
                {/if}
                <button
                  type="button"
                  onclick={() => syncProject(project)}
                  disabled={syncingProject === project.id}
                  class="w-full text-left px-3 py-1.5 text-[12px] text-ink-100 hover:bg-ink-700 flex items-center gap-2 disabled:opacity-50 disabled:cursor-not-allowed"
                >
                  {#if syncingProject === project.id}
                    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="shrink-0 text-muted animate-spin"><path d="M21 12a9 9 0 1 1-9-9 9 9 0 0 1 7.8 4.5"/><polyline points="21 3 21 8 16 8"/></svg>
                  {:else}
                    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" class="shrink-0 text-muted"><path d="M21 12a9 9 0 1 1-9-9 9 9 0 0 1 7.8 4.5"/><polyline points="21 3 21 8 16 8"/></svg>
                  {/if}
                  Sync
                </button>
                <div class="h-px bg-hairline my-1"></div>
                <button
                  type="button"
                  onclick={() => deleteProject(project)}
                  class="w-full text-left px-3 py-1.5 text-[12px] flex items-center gap-2 {pendingDeleteProjectId === project.id ? 'text-del-fg font-semibold hover:bg-ink-700' : 'text-ink-100 hover:bg-ink-700'}"
                >
                  <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" class="shrink-0 {pendingDeleteProjectId === project.id ? 'text-del-fg' : 'text-muted'}"><path d="M18 6 6 18M6 6l12 12"/></svg>
                  {pendingDeleteProjectId === project.id ? "Click again to confirm" : "Delete"}
                </button>
              </div>
            {/if}

            {#if addingTo === project.id && branchPickerAnchor}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="fixed inset-0 z-[150]" onclick={closeBranchPicker}></div>
              <div
                class="fixed z-[151] w-56 max-h-64 overflow-y-auto rounded-md border border-border bg-card shadow-xl py-1"
                style={floatingMenuStyle(branchPickerAnchor, branchPickerFlip)}
              >
                {#if pickerLoading}
                  <div class="px-3 py-2 text-xs text-muted">Loading…</div>
                {:else if availableBranches.length === 0}
                  <div class="px-3 py-2 text-xs text-muted">No other local branches</div>
                {:else}
                  {#each availableBranches as name (name)}
                    <button
                      type="button"
                      onclick={() => pickBranch(project.id, name)}
                      class="w-full text-left px-3 py-1.5 text-[12px] text-fg-2 hover:bg-hover truncate"
                      title={name}
                    >{name}</button>
                  {/each}
                {/if}
              </div>
            {/if}
          </div>

          {#if open}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div
              class="ml-4 pl-3 border-l border-hairline space-y-0.5"
              ondragover={(e) => handleProjectAfterDragOver(e, i)}
              ondrop={(e) => handleProjectDropAtSlot(e, i + 1)}
            >
              <button
                type="button"
                onclick={() => showRepoHome(project.id)}
                title="Repo home for {project.name}"
                aria-label="Home for {project.name}"
                aria-current={atHome ? "page" : undefined}
                data-testid="sidebar-home"
                class="w-full flex items-center gap-2 px-2 py-1 rounded-md text-[12px] text-left {atHome ? 'bg-accent/15 text-fg font-medium' : 'text-fg-3 hover:bg-hover'}"
              >
                <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="shrink-0 {atHome ? 'text-accent' : 'text-muted'}" aria-hidden="true">
                  <path d="M3 10.5 12 3l9 7.5M5 9v11h14V9"/>
                </svg>
                <span class="truncate">Home</span>
              </button>
              {#if project.pr_cache_stale}
                <div class="flex items-center gap-1.5 px-2 py-1">
                  <span class="text-[9px] uppercase tracking-wider text-warning">Stale</span>
                  {#if project.pr_cache_age_ms != null}
                    <span class="text-[9px] text-muted">{formatCacheAge(project.pr_cache_age_ms)} old</span>
                  {/if}
                  {#if loadingPrList}
                    <svg width="9" height="9" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="text-muted animate-spin shrink-0"><path d="M21 12a9 9 0 1 1-3-6.7L21 8"/><path d="M21 3v5h-5"/></svg>
                  {/if}
                </div>
              {/if}
              {#snippet collapsibleSectionHeader(section: SidebarSection, label: string, count: number, sectionIdx: number, showLoading = false)}
                {@const sectionOpen = isSectionOpen(project.id, section)}
                {@const isDragging = sectionDragFrom === sectionIdx}
                {@const showDropBefore = sectionDragFrom !== null && sectionDropAt === sectionIdx && sectionDragFrom !== sectionIdx}
                {#if showDropBefore}
                  <div class="h-0.5 bg-accent rounded-full mx-2" aria-hidden="true"></div>
                {/if}
                <div class="relative {isDragging ? 'opacity-50' : ''}">
                  <button
                    type="button"
                    onclick={() => toggleSection(project.id, section)}
                    draggable={sectionOrder.order.length > 1}
                    ondragstart={(e) => handleSectionDragStart(e, sectionIdx)}
                    ondragover={(e) => handleSectionDragOver(e, sectionIdx)}
                    ondrop={(e) => handleSectionDrop(e, sectionIdx)}
                    ondragend={handleSectionDragEnd}
                    class="w-full flex items-center gap-1.5 px-2 pt-3 pb-1.5 text-left rounded-md hover:bg-hover/60 transition-colors cursor-grab active:cursor-grabbing {sectionOrder.order.length > 1 ? 'dnd-source' : ''}"
                    aria-expanded={sectionOpen}
                  >
                    <span class="flex h-3 w-3 shrink-0 items-center justify-center">
                      <svg
                        width="8"
                        height="8"
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="2.5"
                        class="text-muted transition-transform {sectionOpen ? '' : '-rotate-90'}"
                      >
                        <path d="M6 9l6 6 6-6"/>
                      </svg>
                    </span>
                    <span class="text-[10.5px] font-semibold uppercase tracking-[0.06em] text-muted leading-none">
                      {label}
                    </span>
                    <span class="font-mono text-[10.5px] font-normal text-muted leading-none">{count}</span>
                    {#if showLoading && loadingPrList}
                      <svg width="9" height="9" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="text-muted animate-spin shrink-0"><path d="M21 12a9 9 0 1 1-3-6.7L21 8"/><path d="M21 3v5h-5"/></svg>
                    {/if}
                  </button>
                </div>
              {/snippet}

              {#snippet prRow(pr: PrInfo, depth = 0, inToReview = false)}
                {@const isActivePr = !onRepoHome && isPrShownInTab(project, pr, activeTab)}
                {@const prPending = pendingPrKey === `${project.id}:${pr.number}`}
                {@const prTriaging = triagingPrKey === `${project.id}:${pr.number}` || isPrTriageRunning(project, pr.number)}
                {@const prMenuOpen = isPrRowMenuOpen(project.id, pr.number)}
                {@const prSyncing = syncingPrKey === `${project.id}:${pr.number}`}
                {@const prBusy = prTriaging || prSyncing}
                <div class="group relative flex items-center" role="group" onmouseleave={() => cancelPrPrefetch(project.id, pr.number)}>
                  <button
                    type="button"
                    title="{pr.title} #{pr.number}"
                    onclick={(e) => openPr(project, pr.number, pr.head_ref, e, pr)}
                    onauxclick={(e) => { if (e.button === 1) openPr(project, pr.number, pr.head_ref, e, pr); }}
                    onmouseenter={() => {
                      if (project.remote_only) {
                        scheduleRemotePrPrefetch(project, pr);
                      } else {
                        schedulePrPrefetch(project.id, pr);
                      }
                    }}
                    class="w-full flex items-center gap-2 px-2 py-1 rounded-md text-left pr-7 {(isActivePr || prPending) ? 'bg-accent/15 text-fg font-medium' : 'hover:bg-hover text-fg-3'}"
                    style={depth > 0 ? `padding-left: ${8 + depth * 12}px` : undefined}
                  >
                    {#if depth > 0}
                      <span class="shrink-0 text-[10px] text-muted -mr-1" aria-hidden="true">└</span>
                    {/if}
                    <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="{prIconColor(pr)} shrink-0">
                      <line x1="6" y1="3" x2="6" y2="15"/>
                      <circle cx="18" cy="6" r="3"/>
                      <circle cx="6" cy="18" r="3"/>
                      <path d="M18 9a9 9 0 0 1-9 9"/>
                    </svg>
                    <span class="truncate text-[12px]">{pr.title}</span>
                    {#if prPending}
                      <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="text-muted animate-spin shrink-0">
                        <path d="M21 12a9 9 0 1 1-3-6.7L21 8"/>
                        <path d="M21 3v5h-5"/>
                      </svg>
                    {/if}
                    {#if !inToReview && prNeedsMyReview(pr, project.prs_to_review.some((q) => q.number === pr.number))}
                      <span class="shrink-0 font-mono text-[10px] leading-4 px-1.5 rounded-full text-accent bg-accent/15">review</span>
                    {:else if pr.state === "OPEN" && ciDot(pr)}
                      {@const dot = ciDot(pr)}
                      <i class="w-1.5 h-1.5 rounded-full shrink-0 {dot?.cls}" title={dot?.title}></i>
                    {/if}
                    <span class="shrink-0 text-[10px] mono text-muted">#{pr.number}</span>
                  </button>
                  {#if project.remote}
                    <span class="absolute right-1 inset-y-0 flex items-center {isActivePr || prMenuOpen ? 'opacity-100' : 'opacity-0 group-hover:opacity-100'} transition-opacity">
                      <button
                        type="button"
                        onclick={(e) => openPrRowMenu(project, pr, e)}
                        disabled={prBusy}
                        title="Actions"
                        aria-label="Actions for PR #{pr.number}"
                        aria-expanded={prMenuOpen}
                        aria-haspopup="menu"
                        class="w-5 h-5 rounded flex items-center justify-center text-muted hover:text-fg hover:bg-ink-600 disabled:opacity-50"
                      >
                        {#if prBusy}
                          <svg width="9" height="9" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="animate-spin"><path d="M21 12a9 9 0 1 1-9-9 9 9 0 0 1 7.8 4.5"/><polyline points="21 3 21 8 16 8"/></svg>
                        {:else}
                          <svg width="12" height="12" viewBox="0 0 24 24" fill="currentColor" class="shrink-0" aria-hidden="true">
                            <circle cx="5" cy="12" r="1.5"/>
                            <circle cx="12" cy="12" r="1.5"/>
                            <circle cx="19" cy="12" r="1.5"/>
                          </svg>
                        {/if}
                      </button>
                    </span>
                  {/if}
                </div>
              {/snippet}

              {#each sectionOrder.order as sectionKey, sectionIdx (sectionKey)}
                {@const meta = sectionMeta[sectionKey]}
                {#if sectionKey === "saved" && visibleSavedPrs(project).length > 0}
                  {@render collapsibleSectionHeader("saved", meta.label, visibleSavedPrs(project).length, sectionIdx)}
                  {#if isSectionOpen(project.id, "saved")}
                  {@const savedVisible = visibleSavedPrs(project).slice(0, revealCount(prSavedRevealCountByProject, project.id))}
                  {#each savedVisible as pr (pr.number)}
                    {@render prRow(pr)}
                  {/each}
                  {#if visibleSavedPrs(project).length > savedVisible.length}
                    <button
                      type="button"
                      onclick={() => (prSavedRevealCountByProject = revealMore(prSavedRevealCountByProject, project.id))}
                      class="w-full text-left px-2 py-1 rounded-md text-[12px] text-fg-3 hover:bg-hover"
                    >
                      Show more
                    </button>
                  {/if}
                  {/if}

                {:else if sectionKey === "tracked" && visibleBranches(project).length > 0}
                  {@render collapsibleSectionHeader("tracked", meta.label, visibleBranches(project).length, sectionIdx)}
                  {#if isSectionOpen(project.id, "tracked")}
                  {#each visibleBranches(project) as br (br.name)}
                    {@const isActiveView = !onRepoHome && isBranchShown(project, br.name)}
                    {@const branchPending = pendingBranchKey === `${project.id}:${br.name}`}
                    {@const branchTriaging = triagingBranchKey === `${project.id}:${br.name}` || isBranchTriageRunning(project, br.name)}
                    <div class="group relative flex items-center">
                      {#if isActiveView}
                        <span class="absolute left-0 top-1.5 bottom-1.5 w-0.5 bg-accent rounded-r-sm z-10 pointer-events-none"></span>
                      {/if}
                      <button
                        type="button"
                        title={br.name}
                        onclick={(e) => openBranch(project, br.name, e)}
                        onauxclick={(e) => { if (e.button === 1) openBranch(project, br.name, e); }}
                        class="w-full flex items-center gap-2 px-2 py-1 rounded-md text-[12px] text-left pr-7 {(isActiveView || branchPending) ? 'bg-hover text-fg font-medium' : 'text-fg-3 hover:bg-hover'}"
                      >
                        <!-- Tracker square: purple glow marks the branch open in the active tab. -->
                        <span
                          class="w-[7px] h-[7px] rounded-[2px] shrink-0 mt-px {trackerClass(br.is_merged, isActiveView)}"
                        ></span>
                        <div class="flex flex-col min-w-0 flex-1">
                          <span class="truncate font-mono text-[11.5px]">{br.name}</span>
                          {#if br.worktree_path != null}
                            <span class="truncate text-[10px] text-muted font-mono">worktree · {br.worktree_path.split("/").slice(-2).join("/")}</span>
                          {/if}
                        </div>
                        {#if branchPending}
                          <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="text-muted animate-spin shrink-0 ml-auto">
                            <path d="M21 12a9 9 0 1 1-3-6.7L21 8"/>
                            <path d="M21 3v5h-5"/>
                          </svg>
                        {/if}
                      </button>
                      {#if project.remote || (!br.is_current && !isActiveView)}
                        <span class="absolute right-1 inset-y-0 flex items-center {isActiveView || br.is_current || isBranchRowMenuOpen(project.id, br.name) ? 'opacity-100' : 'opacity-0 group-hover:opacity-100'} transition-opacity">
                          <button
                            type="button"
                            onclick={(e) => openBranchRowMenu(project, br.name, isActiveView, br.is_current, e)}
                            disabled={branchTriaging}
                            title="Actions"
                            aria-label="Actions for branch {br.name}"
                            aria-expanded={isBranchRowMenuOpen(project.id, br.name)}
                            aria-haspopup="menu"
                            class="w-5 h-5 rounded flex items-center justify-center text-muted hover:text-fg hover:bg-ink-600 disabled:opacity-50"
                          >
                            {#if branchTriaging}
                              <svg width="9" height="9" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class="animate-spin"><path d="M21 12a9 9 0 1 1-9-9 9 9 0 0 1 7.8 4.5"/><polyline points="21 3 21 8 16 8"/></svg>
                            {:else}
                              <svg width="12" height="12" viewBox="0 0 24 24" fill="currentColor" class="shrink-0" aria-hidden="true">
                                <circle cx="5" cy="12" r="1.5"/>
                                <circle cx="12" cy="12" r="1.5"/>
                                <circle cx="19" cy="12" r="1.5"/>
                              </svg>
                            {/if}
                          </button>
                        </span>
                      {/if}
                    </div>
                  {/each}
                  {/if}

                {:else if sectionKey === "my_prs" && (visibleMyPrs(project).length > 0 || (loadingPrList && project.my_prs?.length === 0 && !searchActive))}
                  {@render collapsibleSectionHeader("my_prs", meta.label, visibleMyPrs(project).length, sectionIdx, true)}
                  {#if isSectionOpen(project.id, "my_prs")}
                  {#each orderPrsByStack(visibleMyPrs(project)) as row (row.pr.number)}
                    {@render prRow(row.pr, row.depth)}
                  {/each}
                  {/if}

                {:else if sectionKey === "to_review" && (visibleToReviewPrs(project).length > 0 || (loadingPrList && project.prs_to_review?.length === 0 && !searchActive))}
                  {@render collapsibleSectionHeader("to_review", meta.label, visibleToReviewPrs(project).length, sectionIdx, true)}
                  {#if isSectionOpen(project.id, "to_review")}
                  {@const toReviewVisible = visibleToReviewPrs(project).slice(0, revealCount(prRevealCountByProject, project.id))}
                  {#each toReviewVisible as pr (pr.number)}
                    {@render prRow(pr, 0, true)}
                  {/each}
                  {#if visibleToReviewPrs(project).length > toReviewVisible.length}
                    <button
                      type="button"
                      onclick={() => (prRevealCountByProject = revealMore(prRevealCountByProject, project.id))}
                      class="w-full text-left px-2 py-1 rounded-md text-[12px] text-fg-3 hover:bg-hover"
                    >
                      Show more
                    </button>
                  {/if}
                  {/if}

                {:else if sectionKey === "recent" && visibleRecentPrs(project).length > 0}
                  {@render collapsibleSectionHeader("recent", meta.label, visibleRecentPrs(project).length, sectionIdx)}
                  {#if isSectionOpen(project.id, "recent")}
                  {@const recentVisible = visibleRecentPrs(project).slice(0, revealCount(prRecentRevealCountByProject, project.id))}
                  {#each recentVisible as pr (pr.number)}
                    {@render prRow(pr)}
                  {/each}
                  {#if visibleRecentPrs(project).length > recentVisible.length}
                    <button
                      type="button"
                      onclick={() => (prRecentRevealCountByProject = revealMore(prRecentRevealCountByProject, project.id))}
                      class="w-full text-left px-2 py-1 rounded-md text-[12px] text-fg-3 hover:bg-hover"
                    >
                      Show more
                    </button>
                  {/if}
                  {/if}

                {:else if sectionKey === "recently_merged" && (visibleRecentlyMergedPrs(project).length > 0 || (loadingPrList && project.recently_merged?.length === 0 && !searchActive))}
                  {@render collapsibleSectionHeader("recently_merged", meta.label, visibleRecentlyMergedPrs(project).length, sectionIdx, true)}
                  {#if isSectionOpen(project.id, "recently_merged")}
                  {@const mergedVisible = visibleRecentlyMergedPrs(project).slice(0, revealCount(prMergedRevealCountByProject, project.id))}
                  {#each mergedVisible as pr (pr.number)}
                    {@render prRow(pr)}
                  {/each}
                  {#if visibleRecentlyMergedPrs(project).length > mergedVisible.length}
                    <button
                      type="button"
                      onclick={() => (prMergedRevealCountByProject = revealMore(prMergedRevealCountByProject, project.id))}
                      class="w-full text-left px-2 py-1 rounded-md text-[12px] text-fg-3 hover:bg-hover"
                    >
                      Show more
                    </button>
                  {/if}
                  {/if}
                {/if}

                {#if sectionDragFrom !== null && sectionDropAt === sectionOrder.order.length && sectionIdx === sectionOrder.order.length - 1}
                  <div class="h-0.5 bg-accent rounded-full mx-2" aria-hidden="true"></div>
                {/if}
              {/each}
            </div>
          {/if}
        {/each}
        {#if dragFrom !== null && dropAt !== null && dropAt >= displayProjects.length}
          <div class="h-0.5 bg-accent rounded-full mx-2" aria-hidden="true"></div>
        {/if}
      {:else if projects.length > 0 && sidebarSearchNeedle}
        <div class="px-2 py-2 text-[12px] text-muted">No matching projects, branches, or PRs.</div>
      {:else}
        <!-- Fallback: legacy single project derived from worktrees -->
        <div class="flex items-center gap-2 px-2 py-1.5 rounded-md hover:bg-hover text-[12px] text-fg-2">
          <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>
          <span class="truncate">{fallbackProjectName}</span>
          {#if worktrees.length > 1}
            <span class="font-mono text-[10px] text-muted ml-auto">{worktrees.length}</span>
          {/if}
        </div>
      {/if}
    </div>
  </div>
  </div>

  {#if rowActionMenu}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="fixed inset-0 z-[140]" onclick={closeRowActionMenu}></div>
    <div
      class="fixed z-[141] w-40 rounded-md border border-border bg-card shadow-xl py-1"
      role="menu"
      style={floatingMenuStyle(rowActionMenu.anchor, rowActionMenu.flip)}
    >
      {#if rowActionMenu.kind === "pr"}
        {@const menuProject = rowActionMenu.project}
        {@const menuPr = rowActionMenu.pr}
        {@const menuPrTriaging =
          triagingPrKey === `${menuProject.id}:${menuPr.number}` ||
          isPrTriageRunning(menuProject, menuPr.number)}
        {@const menuPrSyncing = syncingPrKey === `${menuProject.id}:${menuPr.number}`}
        <button
          type="button"
          role="menuitem"
          onclick={() => togglePinPr(menuProject, menuPr)}
          class="w-full flex items-center gap-2 text-left px-3 py-1.5 text-[12px] text-fg-2 hover:bg-hover"
        >
          <svg
            class="shrink-0 text-muted"
            width="14"
            height="14"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
          >
            <circle cx="12" cy="10" r="3" />
            <path d="M12 13v8" />
            <path d="M7 6h10l-1 4H8L7 6Z" />
          </svg>
          {isPrPinned(menuProject, menuPr.number) ? "Unpin" : "Pin"}
        </button>
        <button
          type="button"
          role="menuitem"
          onclick={() => syncPr(menuProject, menuPr)}
          disabled={menuPrSyncing}
          class="w-full flex items-center gap-2 text-left px-3 py-1.5 text-[12px] text-fg-2 hover:bg-hover disabled:opacity-50"
        >
          <svg
            class="shrink-0 text-muted"
            width="14"
            height="14"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
          >
            <path d="M3 12a9 9 0 0 1 15-6.7L21 8" />
            <path d="M21 3v5h-5" />
            <path d="M21 12a9 9 0 0 1-15 6.7L3 16" />
            <path d="M3 21v-5h5" />
          </svg>
          Sync
        </button>
        <button
          type="button"
          role="menuitem"
          onclick={() => triagePrFromMenu(menuProject, menuPr)}
          disabled={menuPrTriaging}
          class="w-full flex items-center gap-2 text-left px-3 py-1.5 text-[12px] text-fg-2 hover:bg-hover disabled:opacity-50"
        >
          <svg
            class="shrink-0 text-muted"
            width="14"
            height="14"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
          >
            <path d="M13 2 3 14h9l-1 8 10-12h-9l1-8Z" />
          </svg>
          Triage
        </button>
        <button
          type="button"
          role="menuitem"
          onclick={() => toggleIgnorePr(menuProject, menuPr)}
          class="w-full flex items-center gap-2 text-left px-3 py-1.5 text-[12px] text-fg-2 hover:bg-hover"
        >
          <svg
            class="shrink-0 text-muted"
            width="14"
            height="14"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
          >
            <path d="M9.88 9.88a3 3 0 1 0 4.24 4.24" />
            <path d="M10.73 5.08A10.43 10.43 0 0 1 12 5c7 0 10 7 10 7a13.16 13.16 0 0 1-1.67 2.68" />
            <path d="M6.61 6.61A13.526 13.526 0 0 0 2 12s3 7 10 7a9.74 9.74 0 0 0 5.39-1.61" />
            <line x1="2" y1="2" x2="22" y2="22" />
          </svg>
          {isPrIgnored(menuProject, menuPr.number) ? "Unignore" : "Ignore"}
        </button>
      {:else}
        {@const menuProject = rowActionMenu.project}
        {@const menuBranch = rowActionMenu.branch}
        {@const menuBranchTriaging =
          triagingBranchKey === `${menuProject.id}:${menuBranch}` ||
          isBranchTriageRunning(menuProject, menuBranch)}
        {#if menuProject.remote}
          <button
            type="button"
            role="menuitem"
            onclick={() => triageBranchFromMenu(menuProject, menuBranch)}
            disabled={menuBranchTriaging}
            class="w-full flex items-center gap-2 text-left px-3 py-1.5 text-[12px] text-fg-2 hover:bg-hover disabled:opacity-50"
          >
            <svg
              class="shrink-0 text-muted"
              width="14"
              height="14"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
            >
              <path d="M13 2 3 14h9l-1 8 10-12h-9l1-8Z" />
            </svg>
            Triage
          </button>
        {/if}
        <button
          type="button"
          role="menuitem"
          onclick={() => syncBranch(menuProject, menuBranch)}
          disabled={syncingBranchKey === `${menuProject.id}:${menuBranch}`}
          class="w-full flex items-center gap-2 text-left px-3 py-1.5 text-[12px] text-fg-2 hover:bg-hover disabled:opacity-50"
        >
          <svg
            class="shrink-0 text-muted"
            width="14"
            height="14"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
          >
            <path d="M3 12a9 9 0 0 1 15-6.7L21 8" />
            <path d="M21 3v5h-5" />
            <path d="M21 12a9 9 0 0 1-15 6.7L3 16" />
            <path d="M3 21v-5h5" />
          </svg>
          Sync
        </button>
        {#if !rowActionMenu.isCurrent && !rowActionMenu.isActiveView}
          <button
            type="button"
            role="menuitem"
            onclick={() => removeBranchFromMenu(menuProject.id, menuBranch)}
            class="w-full flex items-center gap-2 text-left px-3 py-1.5 text-[12px] text-del-fg hover:bg-hover"
          >
            <svg
              class="shrink-0"
              width="14"
              height="14"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
            >
              <path
                d="M3 6h18M19 6l-1 14H6L5 6M10 11v6M14 11v6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"
              />
            </svg>
            Remove from view
          </button>
        {/if}
      {/if}
    </div>
  {/if}

  <div class="border-t border-hairline px-2 py-2 shrink-0 flex items-center gap-2 min-w-0 text-[12px] text-fg-2">
    {#if updateAvailable}
      <span class="w-[7px] h-[7px] rounded-full bg-accent shrink-0" class:animate-pulse={updateBusy} title="Update available" aria-hidden="true"></span>
    {/if}
    <span class="font-mono text-[11px] text-fg-3 truncate" title="Installed version">er {appVersion}</span>
    {#if updateAvailable}
      <button
        type="button"
        class="inline-flex items-center max-w-full px-2 py-0.5 rounded-full bg-accent-soft border border-accent-border text-[10px] font-medium text-accent hover:bg-accent/20 transition-colors"
        title={updatePhase.kind === "failed" ? updatePhase.message : updateLabel}
        disabled={updateBusy}
        onclick={startUpdate}
      >
        <span class="truncate">{updateLabel}</span>
      </button>
    {/if}
  </div>
  <button type="button"
    onclick={() => void openSettings(nav)}
    class="px-3 pb-3 pt-1.5 flex items-center gap-2 text-[12px] text-fg-3 shrink-0 hover:bg-hover text-left"
  >
    <AppMark size={24} />
    <span>Settings</span>
  </button>
</aside>
{/if}

<TabOpenModal
  request={prOpenRequest}
  tabCount={tabsResource.tabs.length}
  currentTabLabel={activeTab?.label ?? null}
  onChoose={choosePrOpen}
  onClose={() => (pendingPrOpen = null)}
/>

