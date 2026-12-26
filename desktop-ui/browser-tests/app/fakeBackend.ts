export interface FakeScenario {
  files: number;
  lines: number;
  tabs: number;
  noTour?: boolean;
  tourTabs?: number[];
  unstagedTabs?: number[];
  prTabs?: boolean;
  tourOff?: boolean;
  sidebarPr?: boolean;
}

export interface FakeControl {
  hold(): void;
  release(): void;
  refuse(): void;
}

export interface FakeRequest {
  cmd: string;
  kinds: string[];
  command: string | null;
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
  type Key = { kind: string; tab?: number; hash?: string };
  type Command = { kind: string; mode?: string; key?: number; tab?: number; prNumber?: number };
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
  const tabKeys = Array.from({ length: scenario.tabs }, (_, i) => i + 1);
  const startMode = (k: number) => {
    if (scenario.tourTabs?.includes(k)) return "tour";
    return scenario.unstagedTabs?.includes(k) ? "unstaged" : "branch";
  };
  const state: FakeBackend = {
    requests: [], sent: [], modes: Object.fromEntries(tabKeys.map((k) => [k, startMode(k)])), active: 1,
  };
  const stat = { files: 0, additions: 0, deletions: 0 };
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

  function read(key: Key): unknown {
    const tab = key.tab ?? 0;
    const known = tabKeys.includes(tab);
    switch (key.kind) {
      case "tabs":
        return { kind: "tabs", active: state.active, tabs: tabKeys.map(tabRow) };
      case "projects":
        return {
          kind: "projects",
          projects: scenario.sidebarPr
            ? [{ id: "ledger", name: "ledger", rootPath: "/northwind", remote: "northwind/ledger", remoteOnly: false, autoTriageMaxDiffKb: 0, reviewIgnoreGlobs: [] }]
            : [],
        };
      case "prs":
        return {
          kind: "prs", fetchedAtMs: Date.now(),
          rows: [{
            number: 77, title: "Post ledger entries", headRef: "posting", baseRef: "main", headOid: "a1b2c3", state: "OPEN", isDraft: false,
            author: "ada", assignees: [], reviewers: [], checksState: null, reviewDecision: null, mergedAt: null, updatedAt: "", approvedByMe: false,
          }],
          projects: [{ project: "ledger", mine: [77], toReview: [], recentlyMerged: [], saved: [], recent: [], dismissed: [] }],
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
          local_branch_divergence: null, load_error: null, commits: [], selected_commit_sha: null,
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
        return undefined;
    }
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
    if (command?.kind === "open_pr_review" && command.prNumber !== undefined) {
      const key = Math.max(...tabKeys) + 1;
      tabKeys.push(key);
      opened.set(key, command.prNumber);
      state.modes[key] = "branch";
      state.active = key;
      const changed = [bump({ kind: "tabs" })];
      setTimeout(() => push(changed), 0);
      return { changed, created: "0" };
    }
    if (command?.kind === "set_diff_mode") return sendMode(command);
    return { changed: [], created: "0" };
  }

  Object.assign(window, {
    __fakeBackend: state,
    __fakeControl: control,
    __fakeServiceSelect: (key: number) => {
      state.active = key;
      push([bump({ kind: "tabs" })]);
    },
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
    __fakeServiceChange: (kind: string, tab?: number) => push([bump(tab === undefined ? { kind } : { kind, tab })]),
    __TAURI_INTERNALS__: {
      transformCallback(cb: Handler) {
        const id = nextId++;
        callbacks.set(id, cb);
        return id;
      },
      unregisterCallback: (id: number) => callbacks.delete(id),
      convertFileSrc: (path: string) => path,
      async invoke(cmd: string, args: { keys?: Key[]; command?: Command; event?: string; handler?: number } | undefined) {
        const keys = args?.keys ?? [];
        state.requests.push({ cmd, kinds: keys.map((k) => k.kind), command: args?.command?.kind ?? null });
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
        if (cmd === "browser_present") return { pagesPreserved: true };
        if (cmd === "browser_lease_acquire") return { lease: 1 };
        return null;
      },
    },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
  });
}
