import type { Navigator } from "$lib/nav/navigator";
import { showPage } from "$lib/nav/entryPoints";
import { arenaError, arenaLog, arenaWarn } from "$lib/arena/log";
import { normalizeArenaSnapshot } from "$lib/arena/normalize";
import {
  agentLabelFromSnapshot,
  isArenaRunFromSnapshot,
  isSeededRunFromSnapshot,
  isSingleReviewRun,
  seededVerificationNotice,
} from "$lib/arena/runKind";
import { performUnlessSeeded } from "$lib/arena/runAction";
import type { ArenaStartConfig } from "$lib/arena/types";
import { asErError } from "$lib/protocol/client";
import { arenaFailure, isCostRefusal } from "$lib/arena/failure";
import { LiveReads } from "$lib/arena/liveReads";
import { app } from "$lib/stores/app.svelte";
import { pageView } from "$lib/stores/pageView.svelte";
import { aiReviewFilter } from "$lib/stores/aiReviewFilter.svelte";
import { acceptFlowFindings, arenaAcceptanceRoute, type FlowAcceptanceOrigin } from "$lib/arenaFlowAcceptance";
import { captureHistoryFlowOrigin, openArenaHistory } from "$lib/arenaHistory";
import { refreshOverlayIfCurrent } from "$lib/arenaOverlayRefresh";
import { importableFindings, runDigest } from "$lib/arena/arenaView";
import type { DiffLists } from "$lib/diffList/diffLists.svelte";
import { arenaAdapter } from "$lib/stores/arenaResource.svelte";
import { tabsResource } from "$lib/stores/tabsResource.svelte";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import { reviewFlowAdapter } from "$lib/stores/reviewFlowResource.svelte";
import type {
  ArenaProgressState,
  ArenaRunDigest,
  ArenaRunView,
  ArenaRunSummary,
  ArenaScope,
  ReviewerRef,
} from "$lib/types/arena";

export type ArenaLauncherMode = "arena" | "single";

export interface LiveRunEntry {
  runId: string;
  agentKind?: string;
  title?: string;
}

export interface LiveRunState {
  snapshot: ArenaRunView | null;
  progress: ArenaProgressState | null;
}

export function isArenaRunActive(
  status: ArenaRunSummary["status"] | ArenaRunView["run"]["status"],
): boolean {
  if (status === "queued") return true;
  if (typeof status === "object" && status !== null && "running" in status) return true;
  return false;
}

export {
  isArenaRunFromSnapshot,
  isSingleReviewRun,
} from "$lib/arena/runKind";

export type {
  AgentGroupConfig,
  ArenaStartConfig,
  LauncherReviewerMode,
} from "$lib/arena/types";

class ArenaStore {
  private readonly liveReads = new LiveReads();
  launcherMode = $state<ArenaLauncherMode>("arena");
  launcherOpen = $state(false);
  runningOpen = $state(false);
  runningMinimized = $state(false);
  overlayOpen = $state(false);
  liveRunId = $state<string | null>(null);
  liveRuns = $state<LiveRunEntry[]>([]);
  liveRunStates = $state<Record<string, LiveRunState>>({});
  overlayRunId = $state<string | null>(null);
  /** Flow overlays accept through the bucket-bound flow command. */
  flowAcceptanceOrigin = $state<FlowAcceptanceOrigin | null>(null);
  lastConfig = $state<ArenaStartConfig | null>(null);
  liveSnapshot = $state<ArenaRunView | null>(null);
  overlaySnapshot = $state<ArenaRunView | null>(null);
  progress = $state<ArenaProgressState | null>(null);
  layoutMode = $state<"bracket" | "matrix" | "funnel">("matrix");
  /** Matrix round; null follows the last round of whichever run is open. */
  matrixRound = $state<number | null>(null);
  importExcluded = $state<Record<string, string[]>>({});
  digests = $state<Record<string, ArenaRunDigest>>({});
  private overlaySeq = 0;
  private readonly runTabs = new Map<string, TabKey | null>();
  loading = $state(false);
  runStartedAt = $state<number | null>(null);

  /** @deprecated use liveSnapshot — kept for components not yet migrated */
  get snapshot(): ArenaRunView | null {
    return this.overlayOpen ? this.overlaySnapshot : this.liveSnapshot;
  }

  get activeRunId(): string | null {
    return this.liveRunId;
  }

  get enabled(): boolean {
    return true;
  }

  get summaries(): ArenaRunSummary[] {
    return pageView.current?.arena_runs ?? [];
  }

  /** Runs on the current branch (snapshot list is already branch-filtered; keep client filter as guard). */
  get branchSummaries(): ArenaRunSummary[] {
    const branch = pageView.current?.branch;
    if (!branch) return this.summaries;
    return this.summaries.filter((s) => s.branch_ref === branch);
  }

  get backgroundRuns(): ArenaRunSummary[] {
    return pageView.current?.background_arena_runs ?? [];
  }

  get hasLiveRun(): boolean {
    // A background run on any tab keeps the indicator alive after switching
    // branches — but only while it is genuinely active. Gating on status
    // (rather than list length) avoids a stale indicator in the brief window
    // where a run is Complete on disk but not yet pruned from active_run_ids().
    if (this.backgroundRuns.some((s) => isArenaRunActive(s.status))) return true;
    const id = pageView.current?.active_arena_run ?? this.liveRunId;
    if (!id) return false;
    const sum = this.summaries.find((s) => s.id === id);
    return sum ? isArenaRunActive(sum.status) : this.runningOpen;
  }

  openLauncher(preset?: ReviewerRef[], mode: ArenaLauncherMode = "arena") {
    arenaLog("store: openLauncher", {
      enabled: this.enabled,
      preset: preset?.length ?? 0,
      mode,
    });
    if (!this.enabled) {
      arenaWarn("store: openLauncher blocked — arena disabled");
      return;
    }
    this.launcherMode = mode;
    if (preset?.length) {
      this.lastConfig = {
        reviewers: preset,
        scope: scopeFromMode(pageView.current?.mode),
        rounds: mode === "single" || preset.length < 2 ? 1 : 3,
      };
    }
    this.launcherOpen = true;
  }

  openSingleReviewLauncher() {
    this.openLauncher(undefined, "single");
  }

  closeLauncher() {
    this.launcherOpen = false;
  }

  async startRun(config: ArenaStartConfig) {
    arenaLog("store: startRun", config);
    if (!this.enabled) {
      arenaWarn("store: startRun blocked — arena disabled");
      app.showToast("error", "AI Review Arena is disabled in settings");
      return;
    }
    this.loading = true;
    this.lastConfig = config;
    this.liveRunStates = {};
    const tab = tabsResource.activeKey;
    try {
      const groups = config.agent_groups;
      if (config.mode === "agents" && groups?.length) {
        const runIds = await arenaAdapter.start({
          scope: config.scope,
          files: config.files,
          rounds: config.rounds != null ? Number(config.rounds) : undefined,
          arbiter: config.arbiter,
          confirm: config.confirm ?? false,
          effort: config.effort,
          groups: groups.map((g) => ({
            agent_kind: g.agent_kind,
            models: g.models,
            title: g.title,
          })),
        });
        this.liveRuns = runIds.map((runId, i) => ({
          runId,
          agentKind: groups[i]?.agent_kind,
          title: groups[i]?.title,
        }));
        this.liveRunId = runIds[0] ?? null;
      } else {
        const reviewers = config.reviewers ?? [];
        const [runId] = await arenaAdapter.start({
          title: config.title,
          reviewers,
          scope: config.scope,
          files: config.files,
          rounds: config.rounds != null ? Number(config.rounds) : undefined,
          arbiter: config.arbiter,
          confirm: config.confirm ?? false,
          agent_kind: config.agent_kind,
          effort: config.effort,
        });
        if (!runId) throw new Error("The arena start named no run");
        this.liveRuns = [{ runId, title: config.title }];
        this.liveRunId = runId;
      }
      for (const { runId } of this.liveRuns) this.runTabs.set(runId, tab);
      this.runStartedAt = Date.now();
      this.launcherOpen = false;
      this.runningOpen = true;
      this.runningMinimized = false;
      await this.refreshLiveRun();
    } catch (e) {
      const failure = arenaFailure(e);
      arenaError("store: startRun failed", e);
      this.launcherOpen = true;
      if (!isCostRefusal(failure)) {
        app.showToast("error", failure.message);
      }
      throw failure;
    } finally {
      this.loading = false;
    }
  }

  /**
   * Validate the current tab's expert findings: dedupe them, then rule on the
   * result with one arbiter call. Returns the run id, or null when the experts
   * produced nothing to validate — in which case the toast says so rather than
   * a run being started against an empty set.
   */
  async validateFindings(): Promise<string | null> {
    try {
      const runId = await arenaAdapter.validateFindings();
      if (runId) {
        app.showToast("success", "Validating findings — one arbiter pass");
      } else {
        app.showToast("info", "No expert findings to validate yet");
      }
      return runId;
    } catch (e) {
      app.showToast("error", asErError(e).message);
      throw e;
    }
  }

  async acceptFindings(runId: string, findingIds?: string[]) {
    const knownSnapshot = this.snapshotForRun(runId);
    if (knownSnapshot && isSeededRunFromSnapshot(knownSnapshot)) {
      app.showToast("info", seededVerificationNotice(knownSnapshot));
      return 0;
    }
    let route: ReturnType<typeof arenaAcceptanceRoute> | null = null;
    let flowCommandAttempted = false;
    let flowCommandCompleted = false;
    try {
      route = arenaAcceptanceRoute(this.flowAcceptanceOrigin, runId, findingIds, knownSnapshot?.run.config.run_kind);
      let n: number;
      if (route.kind === "flow") {
        if (!route.findingIds?.length) throw new Error("Flow acceptance requires explicit finding IDs");
        const origin = { erDir: route.erDir, runId: route.runId };
        n = await acceptFlowFindings(
          origin,
          route.runId,
          route.findingIds,
          async (flowRoute) => {
            flowCommandAttempted = true;
            await app.cmd("flow_accept_findings", {
              erDir: flowRoute.erDir,
              runId: flowRoute.runId,
              findingIds: flowRoute.findingIds,
            }, { throwOnError: true });
            flowCommandCompleted = true;
          },
          async (flowOrigin) => normalizeArenaSnapshot(
            await reviewFlowAdapter.getRun(flowOrigin.erDir, flowOrigin.runId),
          ),
        );
      } else {
        n = await arenaAdapter.acceptFindings(route.request.run_id, route.request.finding_ids);
      }
      app.showToast("success", `Accepted ${n} finding(s) into Review`);
      if (this.overlayRunId === runId) {
        await this.refreshOverlayRun();
      }
      return n;
    } catch (e) {
      // app.cmd already reported the mutation failure. Show errors from route
      // validation or the follow-up receipt read here.
      if (route?.kind !== "flow" || !flowCommandAttempted || flowCommandCompleted) {
        app.showToast("error", asErError(e).message);
      }
      throw e;
    }
  }

  private async importSingleReviewToTab(runId: string, snap: ArenaRunView) {
    const label = agentLabelFromSnapshot(snap);
    try {
      const result = await performUnlessSeeded(snap, () =>
        arenaAdapter.acceptFindings(runId),
      );
      if (result.kind === "readOnlyVerification") {
        app.showToast("info", seededVerificationNotice(snap));
        return;
      }
      const n = result.value;
      if (this.belongsToActiveTab(runId)) aiReviewFilter.filter = label;
      if (n > 0) {
        app.showToast(
          "success",
          `${label} review complete — ${n} finding${n === 1 ? "" : "s"} in Review`,
        );
      } else {
        app.showToast("info", `${label} review complete — no new findings to import`);
      }
      arenaLog("store: single review imported to Review tab", { runId, label, n });
    } catch (e) {
      arenaError("store: importSingleReviewToTab failed", e);
      app.showToast("error", asErError(e).message);
    }
  }

  private belongsToActiveTab(runId: string): boolean {
    const tab = this.runTabs.get(runId);
    if (tab === undefined) return this.summaries.some((s) => s.id === runId);
    return tab === tabsResource.activeKey;
  }

  private snapshotForRun(runId: string): ArenaRunView | null {
    const candidates = [
      this.overlaySnapshot,
      this.liveSnapshot,
      ...Object.values(this.liveRunStates).map((state) => state.snapshot),
    ];
    return candidates.find((snap) => snap?.run.id === runId) ?? null;
  }

  private openArenaOverlayForRun(
    runId: string,
    snap: ArenaRunView,
    flowOrigin: FlowAcceptanceOrigin | null = null,
  ) {
    this.flowAcceptanceOrigin = flowOrigin;
    if (this.overlayRunId !== runId) this.matrixRound = null;
    this.overlayRunId = runId;
    this.overlaySnapshot = snap;
    this.overlayOpen = true;
    this.rememberDigest(snap);
    arenaLog("store: arena complete — opening overlay", { runId });
  }

  async refreshLiveRun() {
    if (this.liveRuns.length > 1) {
      await this.refreshAllLiveRuns();
      return;
    }
    const id = this.liveRunId;
    if (!id) {
      arenaWarn("store: refreshLiveRun skipped — no liveRunId");
      return;
    }
    arenaLog("store: refreshLiveRun", { runId: id });
    try {
      const [snap, prog] = await Promise.all([arenaAdapter.get(id), arenaAdapter.progress(id)]);
      this.liveSnapshot = normalizeArenaSnapshot(snap);
      this.progress = prog;
      this.liveRunStates = { [id]: { snapshot: this.liveSnapshot, progress: prog } };
      this.liveReads.succeeded(id);
      this.finishLiveRunIfTerminal(id, this.liveSnapshot.run.status);
    } catch (e) {
      arenaError("store: refreshLiveRun failed", e);
      if (this.liveReads.failedFirst(id)) app.showToast("error", asErError(e).message);
    }
  }

  private finishLiveRunIfTerminal(
    runId: string,
    status: ArenaRunView["run"]["status"],
  ) {
    arenaLog("store: refreshLiveRun status", { runId, status });
    if (status !== "complete" && status !== "failed" && status !== "cancelled") {
      return;
    }
    if (this.liveRuns.length > 1) {
      return;
    }
    this.runningOpen = false;
    this.runningMinimized = false;
    this.runStartedAt = null;
    const snap = this.liveSnapshot;
    if (status === "complete" && snap) {
      if (isSingleReviewRun(this.lastConfig, snap)) {
        void this.importSingleReviewToTab(runId, snap);
      } else if (isArenaRunFromSnapshot(snap)) {
        this.openArenaOverlayForRun(runId, snap);
      } else {
        void this.importSingleReviewToTab(runId, snap);
      }
    } else if (status === "failed") {
      arenaWarn("store: run ended", { status });
      const label = snap ? agentLabelFromSnapshot(snap) : "Review";
      app.showToast(
        "error",
        isSingleReviewRun(this.lastConfig, snap)
          ? `${label} review failed — check provider logs`
          : "Arena run failed — check provider logs",
      );
    }
  }

  private finishBatchIfAllTerminal() {
    const states = this.liveRuns
      .map((e) => this.liveRunStates[e.runId]?.snapshot?.run.status)
      .filter(Boolean);
    if (states.length !== this.liveRuns.length) return;
    if (!states.every((s) => s === "complete" || s === "failed" || s === "cancelled")) {
      return;
    }
    this.runningOpen = false;
    this.runningMinimized = false;
    this.runStartedAt = null;
    const completed = this.liveRuns.filter(
      (e) => this.liveRunStates[e.runId]?.snapshot?.run.status === "complete",
    );
    const arenaComplete = completed.filter((e) => {
      const snap = this.liveRunStates[e.runId]?.snapshot;
      return snap && isArenaRunFromSnapshot(snap);
    });
    const singleComplete = completed.filter((e) => {
      const snap = this.liveRunStates[e.runId]?.snapshot;
      return snap && !isArenaRunFromSnapshot(snap);
    });
    const [first] = arenaComplete;
    if (first) {
      const snap = this.liveRunStates[first.runId]?.snapshot;
      if (snap) {
        this.openArenaOverlayForRun(first.runId, snap);
      }
    }
    for (const entry of singleComplete) {
      const snap = this.liveRunStates[entry.runId]?.snapshot;
      if (snap) {
        void this.importSingleReviewToTab(entry.runId, snap);
      }
    }
    if (states.some((s) => s === "failed")) {
      app.showToast("error", "One or more arena runs failed — check provider logs");
    }
  }

  async refreshAllLiveRuns() {
    if (this.liveRuns.length === 0) return;
    arenaLog("store: refreshAllLiveRuns", { count: this.liveRuns.length });
    const next: Record<string, LiveRunState> = { ...this.liveRunStates };
    await Promise.all(
      this.liveRuns.map(async (entry) => {
        try {
          const [snap, prog] = await Promise.all([
            arenaAdapter.get(entry.runId),
            arenaAdapter.progress(entry.runId),
          ]);
          next[entry.runId] = {
            snapshot: normalizeArenaSnapshot(snap),
            progress: prog,
          };
          this.liveReads.succeeded(entry.runId);
        } catch (e) {
          this.liveReads.failedFirst(entry.runId);
          arenaError("store: refreshAllLiveRuns failed", { runId: entry.runId, e });
        }
      }),
    );
    this.liveRunStates = next;
    const active = this.liveRuns.find((e) => {
      const st = next[e.runId]?.snapshot?.run.status;
      return st != null && isArenaRunActive(st);
    });
    const focus = active ?? this.liveRuns[0];
    if (focus) {
      const st = next[focus.runId];
      if (st?.snapshot) {
        this.liveRunId = focus.runId;
        this.liveSnapshot = st.snapshot;
        this.progress = st.progress;
      }
    }
    this.finishBatchIfAllTerminal();
  }

  minimizeRunning() {
    if (this.runningOpen) this.runningMinimized = true;
  }

  restoreRunning() {
    if (this.runningOpen) this.runningMinimized = false;
  }

  showRunningProgress() {
    const active =
      pageView.current?.active_arena_run ?? this.liveRunId ?? this.backgroundRuns[0]?.id ?? null;
    if (!active) return;
    this.liveRunId = active;
    this.runningOpen = true;
    this.runningMinimized = false;
    this.overlayOpen = false;
    void this.refreshLiveRun();
  }

  async skipToResults() {
    if (this.liveRunId) await this.refreshLiveRun();
    const status = this.liveSnapshot?.run.status;
    if (status !== "complete") {
      app.showToast(
        "info",
        "Run still in progress — wait for completion or cancel",
      );
      return;
    }
    this.runningOpen = false;
    this.runningMinimized = false;
    const snap = this.liveSnapshot;
    const runId = this.liveRunId;
    if (!snap || !runId) return;
    if (isSingleReviewRun(this.lastConfig, snap)) {
      void this.importSingleReviewToTab(runId, snap);
    } else {
      this.openArenaOverlayForRun(runId, snap);
    }
  }

  private cancellableRunIds(): string[] {
    if (this.liveRuns.length > 0) return this.liveRuns.map((e) => e.runId);
    return this.liveRunId ? [this.liveRunId] : [];
  }

  async cancelRun() {
    const ids = this.cancellableRunIds();
    if (ids.length === 0) return;
    arenaLog("store: cancelRun", { runIds: ids });
    try {
      await Promise.all(ids.map((runId) => arenaAdapter.cancel(runId)));
      this.runningOpen = false;
      this.runningMinimized = false;
      this.runStartedAt = null;
      if (this.liveRuns.length > 1) {
        await this.refreshAllLiveRuns();
      } else {
        await this.refreshLiveRun();
      }
    } catch (e) {
      app.showToast("error", asErError(e).message);
    }
  }

  async deleteRun(runId: string) {
    const sum = this.summaries.find((s) => s.id === runId);
    if (sum && isArenaRunActive(sum.status)) {
      app.showToast("error", "Cancel the run before deleting it");
      return;
    }
    // Confirmation is handled inline by the caller (two-step button); native
    // confirm() is a no-op in the Tauri webview.
    try {
      await arenaAdapter.delete(runId);
      if (this.overlayRunId === runId) {
        this.overlayOpen = false;
        this.overlayRunId = null;
        this.overlaySnapshot = null;
      }
      if (this.liveRunId === runId) {
        this.liveRunId = null;
        this.runningOpen = false;
        this.runningMinimized = false;
      }
      app.showToast("success", "Arena run deleted");
    } catch (e) {
      app.showToast("error", asErError(e).message);
    }
  }

  /**
   * Open a run on the arena page. Switching between runs keeps the page up
   * while the next one loads; the flow origin is replaced only once the new
   * snapshot is in hand, so acceptance never pairs one run with another's
   * origin. The sequence number drops a slower response for a run the user
   * already clicked away from.
   */
  async openOverlay(runId?: string) {
    const id = runId ?? this.branchSummaries[0]?.id;
    if (!id) return;
    const seq = ++this.overlaySeq;
    const tab = tabsResource.activeKey;
    const currentFlow = captureHistoryFlowOrigin(pageView.current);
    const bucketErDir = pageView.current?.review_bucket_er_dir ?? null;
    if (!this.overlayOpen) {
      this.flowAcceptanceOrigin = null;
      this.overlayRunId = null;
      this.overlaySnapshot = null;
    }
    try {
      const opened = await openArenaHistory(id, currentFlow, bucketErDir, {
        loadArena: async (historyRunId) => normalizeArenaSnapshot(await arenaAdapter.get(historyRunId)),
        loadFlow: async (origin) => normalizeArenaSnapshot(
          await reviewFlowAdapter.getRun(origin.erDir, origin.runId),
        ),
      });
      if (seq !== this.overlaySeq) return;
      const snap = opened.snapshot;
      if (isArenaRunFromSnapshot(snap)) {
        this.openArenaOverlayForRun(id, snap, opened.flowOrigin);
      } else {
        this.overlayOpen = false;
        this.runTabs.set(id, tab);
        await this.importSingleReviewToTab(id, snap);
      }
    } catch (e) {
      arenaError("store: openOverlay failed", e);
      app.showToast("error", asErError(e).message);
    }
  }

  excludedFor(runId: string): Set<string> {
    return new Set(this.importExcluded[runId] ?? []);
  }

  /** "Leave out of import" and its undo; held in memory, scoped to the run. */
  toggleImportExcluded(runId: string, findingId: string) {
    const cur = this.importExcluded[runId] ?? [];
    const next = cur.includes(findingId) ? cur.filter((id) => id !== findingId) : [...cur, findingId];
    this.importExcluded = { ...this.importExcluded, [runId]: next };
  }

  async importSurvivors(snapshot: ArenaRunView): Promise<number> {
    const ids = importableFindings(snapshot.run, this.excludedFor(snapshot.run.id)).map((f) => f.id);
    if (ids.length === 0) return 0;
    return this.acceptFindings(snapshot.run.id, ids);
  }

  /**
   * "Keep anyway": a human override recorded beside the arbiter's ruling,
   * which the engine keeps as the round-255 ballot and rationale (ADR 0035).
   * The finding still needs the explicit import afterwards (ADR 0024).
   */
  async keepAnyway(runId: string, findingId: string) {
    // `arena_override` resolves runs by id, not through the flow's captured bucket.
    if (this.flowAcceptanceOrigin?.runId === runId) {
      arenaWarn("store: keepAnyway refused — run is flow-managed", { runId });
      return;
    }
    try {
      const snap = normalizeArenaSnapshot(
        await arenaAdapter.override(runId, findingId, "kept", "Kept by the reviewer despite the arbiter"),
      );
      if (this.overlayRunId === runId) {
        this.overlaySnapshot = snap;
        this.rememberDigest(snap);
      }
      app.showToast("success", "Kept for import despite the arbiter");
    } catch (e) {
      app.showToast("error", asErError(e).message);
    }
  }

  async openFileInDiff(nav: Navigator, lists: Pick<DiffLists, "activeDiff">, path: string) {
    this.closeOverlay();
    void showPage(nav, "diff");
    const file = pageView.current?.files.find((f) => f.path === path);
    if (!file) return;
    await app.cmd("select_file", { idx: file.source_index });
    await lists.activeDiff().nav.scrollToFile(path);
  }

  private rememberDigest(snap: ArenaRunView) {
    if (isArenaRunActive(snap.run.status)) return;
    this.digests = { ...this.digests, [snap.run.id]: runDigest(snap) };
  }

  async loadDigest(runId: string): Promise<ArenaRunDigest | null> {
    const known = this.digests[runId];
    if (known) return known;
    try {
      const snap = normalizeArenaSnapshot(await arenaAdapter.get(runId));
      this.rememberDigest(snap);
      return this.digests[runId] ?? null;
    } catch (e) {
      arenaWarn("store: loadDigest failed", { runId, e });
      return null;
    }
  }

  /** Open a Deep run through its captured bucket and retain that origin for
   * acceptance and later overlay refreshes, even after switching tabs. */
  async openFlowOverlay(erDir: string, runId: string) {
    if (!erDir || !runId) return;
    try {
      const snap = normalizeArenaSnapshot(
        await reviewFlowAdapter.getRun(erDir, runId),
      );
      if (snap.run.id !== runId || !isArenaRunFromSnapshot(snap)) {
        throw new Error("The captured flow run is not an arena result");
      }
      this.openArenaOverlayForRun(runId, snap, { erDir, runId });
    } catch (e) {
      arenaError("store: openFlowOverlay failed", e);
      app.showToast("error", asErError(e).message);
    }
  }

  closeOverlay() {
    this.overlayOpen = false;
    const active =
      pageView.current?.active_arena_run ??
      this.liveRunId ??
      this.backgroundRuns[0]?.id;
    if (active && this.hasLiveRun) {
      this.liveRunId = active;
      this.runningOpen = true;
      void this.refreshLiveRun();
    }
  }

  onRevision() {
    if (this.liveRunId && (this.runningOpen || this.runningMinimized)) {
      if (!this.liveReads.moved(arenaAdapter.runsMark(this.cancellableRunIds()))) {
        this.paintProgress();
        return;
      }
      arenaLog("store: onRevision → refreshLiveRun");
      void this.refreshLiveRun();
    } else if (this.overlayOpen && this.overlayRunId) {
      void this.refreshOverlayRun();
    }
  }

  private paintProgress() {
    const states = { ...this.liveRunStates };
    for (const job of arenaAdapter.liveRuns()) {
      if (job.run_id === this.liveRunId) this.progress = job.progress;
      const held = states[job.run_id];
      if (held) states[job.run_id] = { snapshot: held.snapshot, progress: job.progress };
    }
    this.liveRunStates = states;
  }

  async refreshOverlayRun() {
    const requested = this.overlayIdentity();
    const id = requested.runId;
    if (!id) return;
    try {
      await refreshOverlayIfCurrent(
        requested,
        () => this.overlayIdentity(),
        async () => {
          const snap = requested.flowOrigin
            ? await reviewFlowAdapter.getRun(requested.flowOrigin.erDir, id)
            : await arenaAdapter.get(id);
          const normalized = normalizeArenaSnapshot(snap);
          if (normalized.run.id !== id) throw new Error("Arena refresh returned a different run");
          return normalized;
        },
        (normalized) => {
          this.overlaySnapshot = normalized;
          this.rememberDigest(normalized);
        },
      );
    } catch (e) {
      arenaError("store: refreshOverlayRun failed", e);
    }
  }

  private overlayIdentity() {
    const runId = this.overlayRunId;
    const flowOrigin = this.flowAcceptanceOrigin?.runId === runId ? this.flowAcceptanceOrigin : null;
    return { runId, flowOrigin };
  }

  syncFromSnapshot() {
    // Prefer the run we're already tracking; only adopt a background run on
    // another tab when nothing is tracked yet (keeps a live run visible across
    // a branch switch without hijacking it to the newest run when several run
    // concurrently).
    const active =
      pageView.current?.active_arena_run ??
      this.liveRunId ??
      this.backgroundRuns[0]?.id ??
      null;
    if (active === this.liveRunId) return;

    if (!active && this.liveRunId && (this.runningOpen || this.runningMinimized)) {
      return;
    }

    arenaLog("store: syncFromSnapshot", { active, previous: this.liveRunId });
    if (active) {
      this.liveRunId = active;
      if (!this.runningOpen && !this.overlayOpen) {
        this.runningOpen = true;
        this.runStartedAt ??= Date.now();
      }
      if (this.runningOpen || this.runningMinimized) {
        void this.refreshLiveRun();
      }
    } else if (!this.runningOpen && !this.runningMinimized) {
      this.liveRunId = null;
      this.runStartedAt = null;
    }
  }
}

function scopeFromMode(mode: string | undefined): ArenaScope {
  if (mode === "unstaged") return "unstaged";
  if (mode === "staged") return "staged";
  return "branch";
}

export const arena = new ArenaStore();
