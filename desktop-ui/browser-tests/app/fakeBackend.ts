import type { Knowledge } from "../../src/lib/protocol/generated/Knowledge";

export interface FakeScenario {
  files: number;
  lines: number;
  tabs: number;
  noTour?: boolean;
  projects?: { id: string; remote: string | null }[];
  setups?: Record<string, unknown>;
  arch?: { map: object; overlays: Record<number, object>; files?: { path: string; part: string }[]; inside?: Record<string, object>; compared?: Record<string, unknown> };
  journal?: "entries" | "damaged";
  knowledge?: Knowledge;
  resources?: Record<string, unknown>;
  memory?: { id: string; text: string; fromContributor?: boolean }[];
  tourTabs?: number[];
  unstagedTabs?: number[];
  prTabs?: boolean;
  tourOff?: boolean;
  sidebarPr?: boolean;
  commits?: number;
  selectedCommit?: number;
  terminalEditor?: string;
}

export interface FakeControl {
  hold(): void;
  release(): void;
  refuse(): void;
}

export interface FakeRequest {
  cmd: string;
  kinds: string[];
  keys: string[];
  command: string | null;
  root?: string;
  keyRoots?: string[];
  windowDays?: number;
}

export interface FakeBackend {
  requests: FakeRequest[];
  sent: Record<string, unknown>[];
  modes: Record<number, string>;
  active: number;
}

export const LEDGER: FakeScenario = { files: 200, lines: 50, tabs: 2 };

export function installFakeBackend(scenario: FakeScenario): void {
  type Handler = (event: { event: string; id: number; payload: unknown }) => void;
  type Key = { kind: string; tab?: number; hash?: string; root?: string; pr?: number; window_days?: number; remote?: string; query?: string; part?: string };
  type Command = {
    kind: string;
    mode?: string;
    key?: number;
    root?: string;
    remote?: string;
    runId?: string;
    action?: { kind: string; id?: string };
    edit?: { kind: string; id?: string };
    from?: string;
    to?: string;
    tab?: number;
    prNumber?: number;
    replace?: boolean;
  };
  const knowledge = scenario.knowledge;
  let knowledgeKey: Key = { kind: "knowledge" };
  const callbacks = new Map<number, Handler>();
  const listeners = new Map<string, number[]>();
  let nextId = 1;
  const versions = new Map<string, number>();
  const versionOf = (key: Key) => versions.get(`${key.kind}:${key.tab ?? ""}`) ?? 1;
  const bump = (key: Key) => {
    const next = versionOf(key) + 1;
    versions.set(`${key.kind}:${key.tab ?? ""}`, next);
    return { key, version: next };
  };
  const given = structuredClone(scenario.resources ?? {});
  const tabKeys = Array.from({ length: scenario.tabs }, (_, i) => i + 1);
  const activityKey = { kind: "activity", remote: "northwind/ledger" };
  const startMode = (k: number) => {
    if (scenario.tourTabs?.includes(k)) return "tour";
    return scenario.unstagedTabs?.includes(k) ? "unstaged" : "branch";
  };
  const state: FakeBackend = {
    requests: [], sent: [], modes: Object.fromEntries(tabKeys.map((k) => [k, startMode(k)])), active: 1,
  };
  const stat = { files: 0, additions: 0, deletions: 0 };
  const journal = { damaged: scenario.journal === "damaged", undone: false };
  const hoursAgo = (hours: number) => new Date(Date.now() - hours * 3_600_000).toISOString();
  const activityEntries = () => {
    const setup = { kind: "setup_run", run: "run-1" };
    const entry = (id: string, hours: number, area: string, [kind, ...subjects]: string[], trigger: unknown) => ({
      id, at: hoursAgo(hours), area, change: { kind, subjects }, trigger, result: "applied", canUndo: false,
    });
    return [
      ...(journal.undone ? [{ ...entry("e5", 0, "setup", ["setup_undone", "repo_profile", "memory"], setup), result: "undone" }] : []),
      entry("e4", 1, "setup", ["risk_rules_written", "risk_rules"], { kind: "user", action: "rank_importance" }),
      entry("e3", 2, "knowledge", ["knowledge_doc_checked", "storage-layer"], { kind: "review_run", run: "r-9", pr: 421, flow: "deep" }),
      { ...entry("e2", 3, "setup", ["setup_written", "memory", "repo_profile", "risk_rules"], setup), canUndo: !journal.undone },
      entry("e1", 4, "map", ["map_extracted", "warnings:0"], { kind: "watcher", reason: "head_moved" }),
    ];
  };
  const activityOf = () => {
    const entries = journal.damaged ? [] : activityEntries();
    const count = (pick: (e: ReturnType<typeof activityEntries>[number]) => string, value: string) => entries.filter((e) => pick(e) === value).length;
    return {
      kind: "activity", repo: "northwind/ledger", entries, damaged: journal.damaged, hasOlder: false,
      byArea: ["knowledge", "memory", "map", "setup"].map((area) => ({ area, entries: count((e) => e.area, area) })),
      byTrigger: ["review_run", "user", "setup_run", "watcher", "map_extract", "mcp"].map((trigger) => ({
        trigger, entries: count((e) => (e.trigger as { kind: string }).kind, trigger),
      })),
    };
  };
  const commitsOf = () =>
    Array.from({ length: scenario.commits ?? 0 }, (_, i) => ({
      sha: `${i + 1}a2b3c4d5e`, title: `Post ledger batch ${i + 1}`, author: "ada", committed_at: hoursAgo(i + 1),
    }));
  const latePillars = new Map<number, string[]>();
  const areas = ["ledger", "invoices", "payouts"];
  const area = (tab: number) => areas[(tab - 1) % areas.length];
  const pathsOf = (tab: number) =>
    Array.from({ length: scenario.files }, (_, i) => `src/${area(tab)}/entry${String(i).padStart(3, "0")}.js`);
  const hashOf = (tab: number, i: number) => `hash-${area(tab)}-${i}`;
  const rowsOf = (tab: number) =>
    pathsOf(tab).map((path, i) => ({
      path, status: "added", old_path: null, similarity: null, kind: "text", additions: scenario.lines, deletions: 0,
      reviewed: false, compacted: false, risk: null, risk_tier: "", risk_rule: null, finding_count: 0, comment_count: 0,
      question_count: 0, is_lazy_stub: true, source_index: i, cache_key: hashOf(tab, i), preview_key: hashOf(tab, i),
    }));
  const tourOf = (tab: number) => {
    if (scenario.noTour) {
      return { available: false, fresh: false, scope: "branch", title: "", overviewMarkdown: "", pillars: [], createdAt: "", diffHash: "" };
    }
    const paths = pathsOf(tab);
    const third = Math.ceil(paths.length / 3);
    const pillar = (id: string, title: string, from: number, to: number) => ({
      id, title, descriptionMarkdown: `${title} for the northwind ${area(tab)}.`, summaryMarkdown: title, importance: 1,
      foundation: false, reviewedCount: 0, totalCount: to - from,
      files: paths.slice(from, to).map((path) => ({ path, reason: `${title} touches it`, findingIds: [], related: [] })),
    });
    return {
      available: true, fresh: true, scope: scenario.prTabs ? "pr" : "branch", title: `${area(tab)} rework`, overviewMarkdown: `How the ${area(tab)} moves.`,
      pillars: [
        pillar("p-posting", "Posting entries", third, third * 2),
        pillar("p-balance", "Balances", 0, third),
        ...(latePillars.get(tab) ?? []).map((id) => pillar(id, "Payout runs", third * 2, paths.length)),
      ],
      createdAt: "", diffHash: "",
    };
  };
  const ai = {
    fresh: true, stale_reason: null, summary_markdown: null, agent_summaries: {}, high: 0, med: 0, low: 0,
    local_comment_count: 0, github_comment_count: 0, comments: 0, questions: 0, notes: 0, threads: [], findings: [],
    arbiter_dropped: 0, arbiter_merged: 0, arbiter_unmatched: 0, arbiter_regraded: 0, not_posted: 0, recurring: 0,
    round: null, step_back: null, file_risks: [], resolved_findings: [], dropped_findings: [],
    min_trust_default: "informational", review_created_at: null, review_diff_hash: null, has_review_json: false,
    eligible_comment_count: 0, accepted_to_validate: 0, triage: null, checklist: null, diagrams: [], diagram_presets: [],
    open: { must_fix: 0, nits: 0, pre_existing: 0, all_answered: false }, detached: [],
  };
  const opened = new Map<number, number>();
  const tabRow = (key: number) => ({
    key, kind: scenario.prTabs ? "remote_pr" : "branch", label: `northwind ${area(key)}`, repo_root: "/northwind",
    branch: area(key), pr_number: opened.get(key) ?? (scenario.prTabs ? 40 + key : null),
    remote: scenario.prTabs || opened.has(key) ? "northwind/ledger" : null,
    live_branch: null, change_token: `t${key}`,
  });

  const memory = (scenario.memory ?? []).map(({ id, text, fromContributor }) => ({
    id, text, source: "learned", enabled: false, edited: false, sent: false, updatedAt: "2026-12-20T10:00:00Z",
    evidence: 0, status: "waiting", evidenceDetail: null, proposedBy: { flow: "review", pr: 12, prs: [] },
    fromContributor: fromContributor ?? false, used30d: null, lastUsed: null, scope: null, kind: null,
  }));

  function decideMemory(command: Command) {
    const status = command.action?.kind === "reject" ? "rejected" : "kept";
    const row = memory.find((entry) => entry.id === command.action?.id);
    if (row) Object.assign(row, status === "rejected" ? { status } : { status, enabled: true });
    const held = given.memory as { entries: { id: string; status: string }[] } | undefined;
    const entry = held?.entries.find((candidate) => candidate.id === command.action?.id);
    if (entry) entry.status = status;
    const changed = [bump({ kind: "memory", remote: command.remote ?? "" } as Key)];
    setTimeout(() => push(changed), 0);
    return { changed, created: "0" };
  }

  function memoryCounts() {
    const of = (status: string) => memory.filter((row) => row.status === status).length;
    return { waiting: of("waiting"), kept: of("kept"), disabled: of("disabled"), rejected: of("rejected") };
  }

  function read(key: Key): unknown {
    const tab = key.tab ?? 0;
    const known = tabKeys.includes(tab);
    if (Object.hasOwn(given, key.kind)) return given[key.kind];
    switch (key.kind) {
      case "tabs":
        return { kind: "tabs", active: state.active, tabs: tabKeys.map(tabRow) };
      case "branches":
        if (!scenario.sidebarPr) return undefined;
        return {
          kind: "branches", currentBranch: "ledger", autoBranches: [],
          localBranches: [{ name: "ledger", upstream: null, isMerged: false, worktreePath: null, prNumber: null }],
        };
      case "prs":
        return {
          kind: "prs", fetchedAtMs: Date.now(),
          rows: [{
            number: 77, title: "Post ledger entries", headRef: "posting", baseRef: "main", headOid: "a1b2c3", state: "OPEN", isDraft: false,
            author: "ada", assignees: [], reviewers: [], checksState: null, reviewDecision: null, mergedAt: null, updatedAt: "", approvedByMe: false,
          }, {
            number: 78, title: "Close ledger periods", headRef: "closing", baseRef: "main", headOid: "d4e5f6", state: "OPEN", isDraft: false,
            author: "ada", assignees: [], reviewers: [], checksState: null, reviewDecision: null, mergedAt: null, updatedAt: "", approvedByMe: false,
          }],
          projects: [{ project: "ledger", mine: [77, 78], toReview: [], recentlyMerged: [], saved: [], recent: [], dismissed: [] }],
        };
      case "settings":
        if (!scenario.tourOff) return undefined;
        return {
          kind: "settings", settings: { general: [], app: [], terminal: [] }, providers: [],
          reviewModels: { fast: [], standard: [], advanced: [] }, activeEffort: null, familyOptions: [], uninstallPreview: null, theme: "graphite",
          features: { viewBranch: true, viewUnstaged: true, viewStaged: true, viewHistory: true, viewConflicts: true, viewHidden: true, viewTour: false },
          display: { lineNumbers: true, wrapLines: false, splitDiff: false, tabWidth: 4 }, arenaEnabled: true,
        };
      case "log":
        return known ? { kind: "log", entries: [] } : undefined;
      case "diff": {
        if (!known) return undefined;
        const rows = rowsOf(tab);
        return {
          kind: "diff", mode: state.modes[tab], branch: area(tab), base: "main", files: rows, total_count: rows.length,
          diff_stats: { total: { files: rows.length, additions: rows.length * scenario.lines, deletions: 0 }, code: { files: rows.length, additions: rows.length * scenario.lines, deletions: 0 } }, filter: null, filter_suggestions: [],
          preview_context_key: "", review_bucket_er_dir: "", local_branch: null, local_branch_checked_out: false,
          unstaged_stat: stat, staged_stat: stat, built_from_head_oid: null, pr_diff_head_oid: null, base_behind: null,
          local_branch_divergence: null, load_error: null, commits: commitsOf(), selected_commit_sha: commitsOf()[scenario.selectedCommit ?? -1]?.sha ?? null,
        };
      }
      case "annotations":
        if (!known) return undefined;
        return {
          kind: "annotations", ai, tour: tourOf(tab), other_bucket: null,
          view: { repo_root: "/northwind", pr_number: null, branch: area(tab), mode: state.modes[tab] },
        };
      case "hunks": {
        const lines = Array.from({ length: scenario.lines }, (_, i) => ({
          old_num: null, new_num: i + 1, kind: "add", text: `const entry${i} = post(${area(tab)}, ${i});`,
        }));
        return {
          kind: "hunks", hash: key.hash,
          hunks: [{ header: `@@ -0,0 +1,${scenario.lines} @@`, old_start: 0, old_count: 0, new_start: 1, new_count: scenario.lines, lines }],
        };
      }
      default:
        return readRepo(key);
    }
  }

  function projectsOf() {
    const listed = (scenario.projects ?? []).map(({ id, remote }) => ({
      id, name: id, rootPath: `/work/northwind/${id}`, remote, remoteOnly: false, autoTriageMaxDiffKb: 0, reviewIgnoreGlobs: [],
    }));
    const sidebar = { id: "ledger", name: "ledger", rootPath: "/northwind", remote: "northwind/ledger", remoteOnly: false, autoTriageMaxDiffKb: 0, reviewIgnoreGlobs: [] };
    return scenario.sidebarPr ? [sidebar, ...listed] : listed;
  }

  function readArch(key: Key): unknown {
    const arch = scenario.arch;
    if (!arch) return undefined;
    if (key.kind === "arch_map") return { kind: "arch_map", ...arch.map };
    if (key.kind === "arch_part") {
      const inside = arch.inside?.[key.part ?? ""];
      return inside ? { kind: "arch_part", ...inside } : undefined;
    }
    if (key.kind === "arch_files") {
      const query = (key.query ?? "").toLowerCase();
      return { kind: "arch_files", query: key.query, files: (arch.files ?? []).filter((file) => file.path.toLowerCase().includes(query)), more: false };
    }
    const overlay = arch.overlays[key.pr ?? 0];
    return overlay ? { kind: "arch_overlay", ...overlay } : undefined;
  }

  function readRepo(key: Key): unknown {
    switch (key.kind) {
      case "projects":
        return { kind: "projects", projects: projectsOf() };
      case "activity":
        return activityOf();
      case "knowledge":
        knowledgeKey = key;
        return knowledge && structuredClone({ kind: "knowledge", ...knowledge });
      case "memory":
        return {
          kind: "memory", repo: key.remote, entries: memory, notSent: 0, counts: memoryCounts(),
          waitingFromPr: memory.filter((row) => row.status === "waiting").length,
        };
      case "repo_head":
        return { kind: "repo_head", root: key.root, branch: "main", sha: "4f2c9a1d8e" };
      case "repo_setup": {
        const held = scenario.setups?.[key.root ?? ""];
        return held === undefined ? undefined : { kind: "repo_setup", ...(held as object) };
      }
      case "arch_map":
      case "arch_files":
      case "arch_part":
      case "arch_overlay":
        return readArch(key);
      case "analytics": {
        const days = key.window_days ?? 30;
        return {
          kind: "analytics",
          reviews_by_flow: [{ flow: "default", reviews: days, findings: 8, kept: 6, dismissed: 2, median_ms: 360000, wall_ms: 7200000 }],
          reviews_by_depth: [{ depth: "standard", reviews: days }],
          by_kind: [{ category: "correctness", raised: 8, kept: 6, dismissed: 2, top_reason: "Handled by the caller", top_dismissal: "wrong" }],
          findings: { kept: 6, dismissed_wrong: 2, dismissed_intentional: 0, dismissed_does_not_matter: 0 },
          time_to_decide: { timed: 8, not_timed: 0, median_ms: 360000, p90_ms: 720000 },
          dismissed_by_category: [{ category: "correctness", dismissed: 2, decided: 8 }],
          unreadable_buckets: 0,
          memory_helping: { proposals_kept: 3, proposals_rejected: 1, reviews_recorded: days, reviews_with_memory: 4, reviews_with_out_of_date_doc: 1 },
          by_part: [{ part: "ledger", label: "ledger-store", prs: 2, findings: 8, kept: 6, dismissed: 2 }],
        };
      }
      default:
        return undefined;
    }
  }

  function windowOf(keys: Key[]) {
    const days = keys.find((key) => key.kind === "analytics")?.window_days;
    return days === undefined ? {} : { windowDays: days };
  }

  function push(changed: { key: Key; version: number }[]) {
    for (const id of listeners.get("er://resources") ?? []) {
      callbacks.get(id)?.({ event: "er://resources", id, payload: changed });
    }
  }

  let gate: Promise<void> | null = null;
  let open = () => {};
  let refuse = false;
  const control: FakeControl = {
    hold() {
      gate = new Promise<void>((resolve) => (open = resolve));
    },
    release() {
      open();
      gate = null;
    },
    refuse() {
      refuse = true;
    },
  };

  async function sendMode(command: Command) {
    if (command.mode === "tour") {
      (Reflect.get(window, "__fakeTourModeSent") as (() => void) | undefined)?.();
      throw Object.assign(new Error("the desktop never asks for the engine's Tour"), { kind: "internal" });
    }
    await gate;
    if (refuse) throw Object.assign(new Error("ledger tour refused"), { kind: "internal" });
    const tab = command.tab ?? state.active;
    state.modes[tab] = command.mode === "pr_diff" ? "pr" : String(command.mode);
    const changed = [bump({ kind: "diff", tab }), bump({ kind: "annotations", tab })];
    return { changed, created: "0" };
  }

  function closeTab(key: number) {
    const at = tabKeys.indexOf(key);
    if (at < 0) return [];
    tabKeys.splice(at, 1);
    if (state.active === key) state.active = tabKeys[Math.min(at, tabKeys.length - 1)] ?? 0;
    return [bump({ kind: "tabs" })];
  }

  async function select(key: number) {
    await gate;
    if (refuse) throw Object.assign(new Error("ledger tab refused"), { kind: "internal" });
    state.active = key;
    const changed = [bump({ kind: "tabs" })];
    setTimeout(() => push(changed), 0);
    return { changed, created: "0" };
  }

  async function openPr(prNumber: number, replace: boolean) {
    const key = Math.max(...tabKeys) + 1;
    const at = tabKeys.indexOf(state.active);
    if (replace && at >= 0) tabKeys.splice(at, 1, key);
    else tabKeys.push(key);
    opened.set(key, prNumber);
    state.modes[key] = "branch";
    state.active = key;
    const listed = [bump({ kind: "tabs" })];
    setTimeout(() => push(listed), 0);
    await gate;
    const changed = [bump({ kind: "tabs" })];
    setTimeout(() => push(changed), 0);
    return { changed, created: "0" };
  }

  function markChecked(id: string | undefined) {
    if (refuse) throw Object.assign(new Error("ledger knowledge refused"), { kind: "internal" });
    const doc = knowledge?.docs.find((row) => row.id === id);
    if (doc) Object.assign(doc, { freshness: "current", changedPct: 0, newFiles: [], mostChanged: [] });
    const changed = [bump(knowledgeKey)];
    setTimeout(() => push(changed), 0);
    return { changed, created: "0" };
  }

  function send(command: Command | undefined) {
    if (command) state.sent.push({ ...command });
    if (command?.kind === "select_tab" && command.key !== undefined && tabKeys.includes(command.key)) {
      return select(command.key);
    }
    if (command?.kind === "close_tab" && command.key !== undefined) {
      const changed = closeTab(command.key);
      setTimeout(() => push(changed), 0);
      return { changed, created: "0" };
    }
    if (command?.kind === "open_pr_review" && command.prNumber !== undefined) return openPr(command.prNumber, command.replace === true);
    if (command?.kind === "set_diff_mode") return sendMode(command);
    return sendRepo(command);
  }

  type ArchCall = { from: string; to: string; allowed?: boolean };
  type ArchHeld = { edges: ArchCall[]; findings: { edge?: { from: string; to: string } | null }[] };

  function markArch(command: Command) {
    const map = scenario.arch?.map as ArchHeld | undefined;
    if (!map) return { changed: [], created: "0" };
    const same = (edge: { from: string; to: string } | null | undefined) => edge?.from === command.from && edge?.to === command.to;
    map.edges = map.edges.map((edge) => (same(edge) ? { ...edge, allowed: true } : edge));
    map.findings = map.findings.filter((finding) => !same(finding.edge));
    const changed = [bump({ kind: "arch_map", remote: "northwind/ledger", root: command.root })];
    setTimeout(() => push(changed), 0);
    return { changed, created: "0" };
  }

  function compareArch(command: Command) {
    const arch = scenario.arch as { map: { compare?: unknown }; compared?: Record<string, unknown> } | undefined;
    const done = arch?.compared;
    if (!arch || !done) return { changed: [], created: "0" };
    const key = { kind: "arch_map", remote: "northwind/ledger", root: command.root };
    const lists = Object.fromEntries(Object.entries(done).map(([name, value]) => [name, Array.isArray(value) ? [] : value]));
    arch.map.compare = { ...lists, extracting: true, error: null };
    const changed = [bump(key)];
    setTimeout(() => push(changed), 0);
    setTimeout(() => {
      arch.map.compare = done;
      push([bump(key)]);
    }, 50);
    return { changed, created: "0" };
  }

  function sendRepo(command: Command | undefined) {
    if (command?.kind === "mark_arch_exception") return markArch(command);
    if (command?.kind === "compare_arch") return compareArch(command);
    if (command?.kind === "knowledge_edit" && command.edit?.kind === "mark_checked") return markChecked(command.edit.id);
    if (command?.kind === "memory_proposal") return decideMemory(command);
    if (command?.kind === "undo_setup_run" || command?.kind === "reset_journal") {
      if (command.kind === "undo_setup_run") journal.undone = true;
      else journal.damaged = false;
      const changed = [bump(activityKey)];
      setTimeout(() => push(changed), 0);
      return { changed, created: "0" };
    }
    return { changed: [], created: "0" };
  }

  const EXPORTED_REVIEW = [
    "# Review: northwind/ledger",
    "",
    "### src/ledger/post.ts:12 — Question (open)",
    "Why does posting round before it converts?",
    "",
    "### src/ledger/post.ts:40 — Note (open)",
    "Reads the rate twice.",
    "",
  ].join("\n");

  function answer(cmd: string, args: { path?: string; cacheKey?: string } | undefined) {
    if (cmd === "line_commits") return { path: args?.path, cache_key: args?.cacheKey, commits: [], added: [], deleted: [] };
    if (cmd === "browser_present") return { pagesPreserved: true };
    if (cmd === "browser_lease_acquire") return { lease: 1, pagesPreserved: true };
    if (cmd === "export_review") return EXPORTED_REVIEW;
    if (cmd === "export_review_to_file") return "/work/northwind/ledger/review.md";
    if (cmd === "open_source" && scenario.terminalEditor) return { kind: "terminal_editor", target: scenario.terminalEditor };
    if (cmd === "open_in_vscode") return { kind: "opened_local", target: `/northwind/${args?.path ?? ""}` };
    return null;
  }

  Object.assign(window, {
    __fakeBackend: state,
    __fakeControl: control,
    __fakeSetupPush: (root: string) => push([bump({ kind: "repo_setup", root })]),
    __fakePush: (key: Key) => push([bump(key)]),
    __fakeTouch: (key: Key) => push([bump(key)]),
    __fakeServiceChange: (key: Key | string, tab?: number) => push([bump(typeof key === "string" ? { kind: key, ...(tab === undefined ? {} : { tab }) } : key)]),
    __fakeServicePush: (key: Key) => push([bump(key)]),
    __fakeServiceSelect: (key: number) => {
      state.active = key;
      push([bump({ kind: "tabs" })]);
    },
    __fakeServiceJournal: () => push([bump(activityKey)]),
    __fakeServiceClose: (key: number) => push(closeTab(key)),
    __fakeServiceReplace: (from: number, to: number) => {
      const at = tabKeys.indexOf(from);
      if (at < 0) return;
      tabKeys[at] = to;
      state.modes[to] = state.modes[from];
      if (state.active === from) state.active = to;
      push([bump({ kind: "tabs" })]);
    },
    __fakeServiceOpen: (key: number) => {
      if (!tabKeys.includes(key)) tabKeys.push(key);
      state.modes[key] = startMode(key);
      state.active = key;
      push([bump({ kind: "tabs" })]);
    },
    __fakeServiceAddPillar: (tab: number, id: string) => {
      latePillars.set(tab, [...(latePillars.get(tab) ?? []), id]);
      push([bump({ kind: "annotations", tab })]);
    },
    __TAURI_INTERNALS__: {
      transformCallback(cb: Handler) {
        const id = nextId++;
        callbacks.set(id, cb);
        return id;
      },
      unregisterCallback: (id: number) => callbacks.delete(id),
      convertFileSrc: (path: string) => path,
      async invoke(cmd: string, args: { keys?: Key[]; command?: Command; event?: string; handler?: number; path?: string; cacheKey?: string } | undefined) {
        const keys = args?.keys ?? [];
        state.requests.push({
          cmd, kinds: keys.map((k) => k.kind), command: args?.command?.kind ?? null,
          keyRoots: keys.flatMap((k) => (k.root === undefined ? [] : [k.root])),
          keys: keys.map((k) => (k.remote === undefined ? k.kind : `${k.kind}:${k.remote}`)),
          ...(args?.command?.root === undefined ? {} : { root: args.command.root }),
          ...windowOf(keys),
        });
        if (cmd === "plugin:event|listen" && args?.event !== undefined && args.handler !== undefined) {
          listeners.set(args.event, [...(listeners.get(args.event) ?? []), args.handler]);
          return args.handler;
        }
        if (cmd === "er_fetch") {
          return keys.flatMap((key) => {
            const value = read(key);
            return value === undefined ? [] : [{ key, version: versionOf(key), value }];
          });
        }
        if (cmd === "er_versions") return keys.map(versionOf);
        if (cmd === "er_send") return send(args?.command);
        return answer(cmd, args);
      },
    },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
  });
}
