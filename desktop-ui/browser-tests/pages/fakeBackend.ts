export interface FakeScenario {
  files: number;
  lines: number;
}

export interface FakeRequest {
  cmd: string;
  kinds: string[];
  command: string | null;
}

export interface FakeBackend {
  requests: FakeRequest[];
  mode: string;
}

export function installFakeBackend(scenario: FakeScenario): void {
  type Handler = (event: { event: string; id: number; payload: unknown }) => void;
  type Key = { kind: string; tab?: number; hash?: string };
  const callbacks = new Map<number, Handler>();
  let nextId = 1;
  let version = 1;
  const state: FakeBackend = { requests: [], mode: "branch" };
  const stat = { files: 0, additions: 0, deletions: 0 };
  const paths = Array.from({ length: scenario.files }, (_, i) => `src/ledger/entry${String(i).padStart(2, "0")}.js`);
  const hashOf = (i: number) => `hash-ledger-${i}`;
  const rows = paths.map((path, i) => ({
    path, status: "added", old_path: null, similarity: null, kind: "text", additions: scenario.lines, deletions: 0,
    reviewed: false, compacted: false, risk: null, risk_tier: "", risk_rule: null, finding_count: 0, comment_count: 0,
    question_count: 0, is_lazy_stub: true, source_index: i, cache_key: hashOf(i), preview_key: hashOf(i),
  }));
  const half = Math.ceil(paths.length / 3);
  const pillar = (id: string, title: string, from: number, to: number) => ({
    id, title, descriptionMarkdown: `${title} for the northwind ledger.`, summaryMarkdown: title, importance: 1,
    foundation: false, reviewedCount: 0, totalCount: to - from,
    files: paths.slice(from, to).map((path) => ({ path, reason: `${title} touches it`, findingIds: [], related: [] })),
  });
  const tour = {
    available: true, fresh: true, scope: "branch", title: "Ledger rework", overviewMarkdown: "How the ledger moves.",
    pillars: [pillar("p-posting", "Posting entries", half, half * 2), pillar("p-balance", "Balances", 0, half)],
    createdAt: "", diffHash: "",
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
  const tab = {
    key: 1, kind: "branch", label: "northwind", repo_root: "/northwind", branch: "ledger", pr_number: null,
    remote: null, live_branch: null, change_token: "x",
  };

  function read(key: Key): unknown {
    switch (key.kind) {
      case "tabs":
        return { kind: "tabs", active: 1, tabs: [tab] };
      case "diff":
        if (key.tab !== 1) return undefined;
        return {
          kind: "diff", mode: state.mode, branch: "ledger", base: "main", files: rows, total_count: rows.length,
          diff_stats: { additions: rows.length * scenario.lines, deletions: 0 }, filter: null, filter_suggestions: [],
          preview_context_key: "", review_bucket_er_dir: "", local_branch: null, local_branch_checked_out: false,
          unstaged_stat: stat, staged_stat: stat, built_from_head_oid: null, pr_diff_head_oid: null, base_behind: null,
          local_branch_divergence: null, load_error: null, commits: [], selected_commit_sha: null,
        };
      case "annotations":
        if (key.tab !== 1) return undefined;
        return {
          kind: "annotations", ai, tour, other_bucket: null,
          view: { repo_root: "/northwind", pr_number: null, branch: "ledger", mode: state.mode },
        };
      case "hunks": {
        const lines = Array.from({ length: scenario.lines }, (_, i) => ({
          old_num: null, new_num: i + 1, kind: "add", text: `const entry${i} = post(ledger, ${i});`,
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

  Object.assign(window, {
    __fakeBackend: state,
    __TAURI_INTERNALS__: {
      transformCallback(cb: Handler) {
        const id = nextId++;
        callbacks.set(id, cb);
        return id;
      },
      unregisterCallback: (id: number) => callbacks.delete(id),
      convertFileSrc: (path: string) => path,
      async invoke(cmd: string, args: { keys?: Key[]; command?: { kind: string; mode?: string } } | undefined) {
        const keys = args?.keys ?? [];
        state.requests.push({ cmd, kinds: keys.map((k) => k.kind), command: args?.command?.kind ?? null });
        if (cmd === "er_fetch") {
          return keys.flatMap((key) => {
            const value = read(key);
            return value === undefined ? [] : [{ key, version, value }];
          });
        }
        if (cmd === "er_versions") return keys.map(() => version);
        if (cmd === "er_send") {
          const command = args?.command;
          if (command?.kind !== "set_diff_mode") return { changed: [], created: "0" };
          state.mode = command.mode === "pr_diff" ? "pr" : String(command.mode);
          version += 1;
          return { changed: [{ key: { kind: "diff", tab: 1 }, version }, { key: { kind: "annotations", tab: 1 }, version }], created: "0" };
        }
        return null;
      },
    },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
  });
}
