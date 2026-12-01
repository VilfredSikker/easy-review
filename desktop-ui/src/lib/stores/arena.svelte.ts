import { invoke } from "@tauri-apps/api/core";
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
import { app } from "$lib/stores/app.svelte";
import { aiReviewFilter } from "$lib/stores/aiReviewFilter.svelte";
import { acceptFlowFindings, arenaAcceptanceRoute, type FlowAcceptanceOrigin } from "$lib/arenaFlowAcceptance";
import { captureHistoryFlowOrigin, openArenaHistory } from "$lib/arenaHistory";
import { refreshOverlayIfCurrent } from "$lib/arenaOverlayRefresh";
import { importableFindings, runDigest } from "$lib/arena/arenaView";
import { diffNav } from "$lib/stores/diffNav.svelte";
import type {
  ArenaProgressState,
  ArenaRunDigest,
  ArenaRunSnapshot,
  ArenaRunSummary,
  ArenaScope,
  ReviewerRef,
} from "$lib/types/arena";

export type ArenaLauncherMode = "arena" | "single";
export type LauncherReviewerMode = "models" | "agents";

export interface AgentGroupConfig {
  agent_kind: string;
  models: ReviewerRef[];
  title?: string;
}

export interface ArenaStartConfig {
  title?: string;
  agent_kind?: string;
  mode?: LauncherReviewerMode;
  reviewers?: ReviewerRef[];
  agent_groups?: AgentGroupConfig[];
  scope: ArenaScope;
  rounds?: number;
  arbiter?: ReviewerRef;
  files?: string[];
  confirm?: boolean;
  effort?: string;
}

export interface LiveRunEntry {
  runId: string;
  agentKind?: string;
  title?: string;
}

export interface LiveRunState {
  snapshot: ArenaRunSnapshot | null;
  progress: ArenaProgressState | null;
}

export function isArenaRunActive(
  status: ArenaRunSummary["status"] | ArenaRunSnapshot["run"]["status"],
): boolean {
  if (status === "queued") return true;
  if (typeof status === "object" && status !== null && "running" in status) return true;
  return false;
}

export {
  isArenaRunFromSnapshot,
  isSingleReviewRun,
} from "$lib/arena/runKind";

class ArenaStore {
  launcherMode = $state<ArenaLauncherMode>("arena");
  launcherOpen = $state(false);
  runningOpen = $state(false);
  runningMinimized = $state(false);
  overlayOpen = $state(false);
  liveRunId = $state<string | null>(null);
  liveRuns = $state<LiveRunEntry[]>([]);
  liveRunStates = $state<Record<string, LiveRunState>>({});
  overlayRunId = $state<string | null>(null);
  flowAcceptanceOrigin = $state<FlowAcceptanceOrigin | null>(null);
  lastConfig = $state<ArenaStartConfig | null>(null);
  liveSnapshot = $state<ArenaRunSnapshot | null>(null);
  overlaySnapshot = $state<ArenaRunSnapshot | null>(null);
  progress = $state<ArenaProgressState | null>(null);
  layoutMode = $state<"bracket" | "matrix" | "funnel">("matrix");
  matrixRound = $state<number | null>(null);
  importExcluded = $state<Record<string, string[]>>({});
  digests = $state<Record<string, ArenaRunDigest>>({});
  private overlaySeq = 0;
  loading = $state(false);
  runStartedAt = $state<number | null>(null);

  get snapshot(): ArenaRunSnapshot | null {
    return this.overlayOpen ? this.overlaySnapshot : this.liveSnapshot;
  }

  get activeRunId(): string | null {
    return this.liveRunId;
  }

  get enabled(): boolean {
    return true;
  }

  get summaries(): ArenaRunSummary[] {
    return app.snapshot?.arena_runs ?? [];
  }

  get branchSummaries(): ArenaRunSummary[] {
    const branch = app.snapshot?.branch;
    if (!branch) return this.summaries;
    return this.summaries.filter((s) => s.branch_ref === branch);
  }

  get backgroundRuns(): ArenaRunSummary[] {
    return app.snapshot?.background_arena_runs ?? [];
  }

  get hasLiveRun(): boolean {
    if (this.backgroundRuns.some((s) => isArenaRunActive(s.status))) return true;
    const id = app.snapshot?.active_arena_run ?? this.liveRunId;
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
        scope: scopeFromMode(app.snapshot?.mode),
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
    try {
      const groups = config.agent_groups;
      if (config.mode === "agents" && groups?.length) {
        const runIds = await invoke<string[]>("arena_start_batch", {
          req: {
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
          },
        });
        this.liveRuns = runIds.map((runId, i) => ({
          runId,
          agentKind: groups[i]?.agent_kind,
          title: groups[i]?.title,
        }));
        this.liveRunId = runIds[0] ?? null;
      } else {
        const reviewers = config.reviewers ?? [];
        const runId = await invoke<string>("arena_start", {
          req: {
            title: config.title,
            reviewers,
            scope: config.scope,
            files: config.files,
            rounds: config.rounds != null ? Number(config.rounds) : undefined,
            arbiter: config.arbiter,
            confirm: config.confirm ?? false,
            agent_kind: config.agent_kind,
            effort: config.effort,
          },
        });
        this.liveRuns = [{ runId, title: config.title }];
        this.liveRunId = runId;
      }
      this.runStartedAt = Date.now();
      this.launcherOpen = false;
      this.runningOpen = true;
      this.runningMinimized = false;
      await this.refreshLiveRun();
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      arenaError("store: startRun failed", e);
      this.launcherOpen = true;
      if (!msg.includes("exceeds limit")) {
        app.showToast("error", msg);
      }
      throw e;
    } finally {
      this.loading = false;
    }
  }

  async validateFindings(): Promise<string | null> {
    try {
      const runId = await invoke<string | null>("arena_validate_findings");
      if (runId) {
        app.showToast("success", "Validating findings — one arbiter pass");
      } else {
        app.showToast("info", "No expert findings to validate yet");
      }
      return runId;
    } catch (e) {
      app.showToast("error", e instanceof Error ? e.message : String(e));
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
            await invoke<ArenaRunSnapshot>("flow_get_run", { erDir: flowOrigin.erDir, runId: flowOrigin.runId }),
          ),
        );
      } else {
        n = await invoke<number>("arena_accept_findings", { req: route.request });
      }
      app.showToast("success", `Accepted ${n} finding(s) into Review`);
      if (this.overlayRunId === runId) {
        await this.refreshOverlayRun();
      }
      return n;
    } catch (e) {
      if (route?.kind !== "flow" || !flowCommandAttempted || flowCommandCompleted) {
        app.showToast("error", e instanceof Error ? e.message : String(e));
      }
      throw e;
    }
  }

  private async importSingleReviewToTab(runId: string, snap: ArenaRunSnapshot) {
    const label = agentLabelFromSnapshot(snap);
    try {
      const result = await performUnlessSeeded(snap, () =>
        invoke<number>("arena_accept_findings", {
          req: { run_id: runId, finding_ids: undefined },
        }),
      );
      if (result.kind === "readOnlyVerification") {
        app.showToast("info", seededVerificationNotice(snap));
        return;
      }
      const n = result.value;
      aiReviewFilter.filter = label;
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
      app.showToast("error", e instanceof Error ? e.message : String(e));
    }
  }

  private snapshotForRun(runId: string): ArenaRunSnapshot | null {
    const candidates = [
      this.overlaySnapshot,
      this.liveSnapshot,
      ...Object.values(this.liveRunStates).map((state) => state.snapshot),
    ];
    return candidates.find((snap) => snap?.run.id === runId) ?? null;
  }

  private openArenaOverlayForRun(
    runId: string,
    snap: ArenaRunSnapshot,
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
      const [snap, prog] = await Promise.all([
        invoke<ArenaRunSnapshot>("arena_get", { runId: id }),
        invoke<ArenaProgressState>("arena_progress", { runId: id }),
      ]);
      this.liveSnapshot = normalizeArenaSnapshot(snap);
      this.progress = prog;
      this.liveRunStates = { [id]: { snapshot: this.liveSnapshot, progress: prog } };
      this.finishLiveRunIfTerminal(id, this.liveSnapshot.run.status);
    } catch (e) {
      arenaError("store: refreshLiveRun failed", e);
      app.showToast("error", e instanceof Error ? e.message : String(e));
    }
  }

  private finishLiveRunIfTerminal(
    runId: string,
    status: ArenaRunSnapshot["run"]["status"],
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
            invoke<ArenaRunSnapshot>("arena_get", { runId: entry.runId }),
            invoke<ArenaProgressState>("arena_progress", { runId: entry.runId }),
          ]);
          next[entry.runId] = {
            snapshot: normalizeArenaSnapshot(snap),
            progress: prog,
          };
        } catch (e) {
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
      app.snapshot?.active_arena_run ?? this.liveRunId ?? this.backgroundRuns[0]?.id ?? null;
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
      await Promise.all(ids.map((runId) => invoke("arena_cancel", { runId })));
      this.runningOpen = false;
      this.runningMinimized = false;
      this.runStartedAt = null;
      if (this.liveRuns.length > 1) {
        await this.refreshAllLiveRuns();
      } else {
        await this.refreshLiveRun();
      }
    } catch (e) {
      app.showToast("error", String(e));
    }
  }

  async deleteRun(runId: string) {
    const sum = this.summaries.find((s) => s.id === runId);
    if (sum && isArenaRunActive(sum.status)) {
      app.showToast("error", "Cancel the run before deleting it");
      return;
    }
    try {
      await invoke("arena_delete", { runId });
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
      app.showToast("error", e instanceof Error ? e.message : String(e));
    }
  }

  async openOverlay(runId?: string) {
    const id = runId ?? this.branchSummaries[0]?.id;
    if (!id) return;
    const seq = ++this.overlaySeq;
    const currentFlow = captureHistoryFlowOrigin(app.snapshot);
    if (!this.overlayOpen) {
      this.flowAcceptanceOrigin = null;
      this.overlayRunId = null;
      this.overlaySnapshot = null;
    }
    try {
      const opened = await openArenaHistory(id, currentFlow, {
        loadArena: async (historyRunId) => normalizeArenaSnapshot(
          await invoke<ArenaRunSnapshot>("arena_get", { runId: historyRunId }),
        ),
        loadFlow: async (origin) => normalizeArenaSnapshot(
          await invoke<ArenaRunSnapshot>("flow_get_run", { erDir: origin.erDir, runId: origin.runId }),
        ),
      });
      if (seq !== this.overlaySeq) return;
      const snap = opened.snapshot;
      if (isArenaRunFromSnapshot(snap)) {
        this.openArenaOverlayForRun(id, snap, opened.flowOrigin);
      } else {
        this.overlayOpen = false;
        await this.importSingleReviewToTab(id, snap);
      }
    } catch (e) {
      arenaError("store: openOverlay failed", e);
      app.showToast("error", String(e));
    }
  }

  excludedFor(runId: string): Set<string> {
    return new Set(this.importExcluded[runId] ?? []);
  }

  toggleImportExcluded(runId: string, findingId: string) {
    const cur = this.importExcluded[runId] ?? [];
    const next = cur.includes(findingId) ? cur.filter((id) => id !== findingId) : [...cur, findingId];
    this.importExcluded = { ...this.importExcluded, [runId]: next };
  }

  async importSurvivors(snapshot: ArenaRunSnapshot): Promise<number> {
    const ids = importableFindings(snapshot.run, this.excludedFor(snapshot.run.id)).map((f) => f.id);
    if (ids.length === 0) return 0;
    return this.acceptFindings(snapshot.run.id, ids);
  }

  async keepAnyway(runId: string, findingId: string) {
    if (this.flowAcceptanceOrigin?.runId === runId) {
      arenaWarn("store: keepAnyway refused — run is flow-managed", { runId });
      return;
    }
    try {
      const snap = normalizeArenaSnapshot(
        await invoke<ArenaRunSnapshot>("arena_override", {
          req: {
            run_id: runId,
            finding_id: findingId,
            verdict: "kept",
            note: "Kept by the reviewer despite the arbiter",
          },
        }),
      );
      if (this.overlayRunId === runId) {
        this.overlaySnapshot = snap;
        this.rememberDigest(snap);
      }
      app.showToast("success", "Kept for import despite the arbiter");
    } catch (e) {
      app.showToast("error", e instanceof Error ? e.message : String(e));
    }
  }

  async openFileInDiff(path: string) {
    this.closeOverlay();
    app.setMainView("diff");
    const file = app.snapshot?.files.find((f) => f.path === path);
    if (!file) return;
    await app.cmd("select_file", { idx: file.source_index });
    await diffNav.scrollToFile(path);
  }

  private rememberDigest(snap: ArenaRunSnapshot) {
    if (isArenaRunActive(snap.run.status)) return;
    this.digests = { ...this.digests, [snap.run.id]: runDigest(snap) };
  }

  async loadDigest(runId: string): Promise<ArenaRunDigest | null> {
    const known = this.digests[runId];
    if (known) return known;
    try {
      const snap = normalizeArenaSnapshot(await invoke<ArenaRunSnapshot>("arena_get", { runId }));
      this.rememberDigest(snap);
      return this.digests[runId] ?? null;
    } catch (e) {
      arenaWarn("store: loadDigest failed", { runId, e });
      return null;
    }
  }

  async openFlowOverlay(erDir: string, runId: string) {
    if (!erDir || !runId) return;
    try {
      const snap = normalizeArenaSnapshot(
        await invoke<ArenaRunSnapshot>("flow_get_run", { erDir, runId }),
      );
      if (snap.run.id !== runId || !isArenaRunFromSnapshot(snap)) {
        throw new Error("The captured flow run is not an arena result");
      }
      this.openArenaOverlayForRun(runId, snap, { erDir, runId });
    } catch (e) {
      arenaError("store: openFlowOverlay failed", e);
      app.showToast("error", e instanceof Error ? e.message : String(e));
    }
  }

  closeOverlay() {
    this.overlayOpen = false;
    const active =
      app.snapshot?.active_arena_run ??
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
      arenaLog("store: onRevision → refreshLiveRun");
      void this.refreshLiveRun();
    } else if (this.overlayOpen && this.overlayRunId) {
      void this.refreshOverlayRun();
    }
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
            ? await invoke<ArenaRunSnapshot>("flow_get_run", { erDir: requested.flowOrigin.erDir, runId: id })
            : await invoke<ArenaRunSnapshot>("arena_get", { runId: id });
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
    const active =
      app.snapshot?.active_arena_run ??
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
