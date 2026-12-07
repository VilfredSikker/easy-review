import type { Ai, PageView } from "../pageTypes";
import { profileEnabled, profileLogRateLimited } from "../profileLog";
import { countKept, shareUnchanged } from "./viewShare";

export type ViewOverlay = (view: PageView) => PageView;

const EMPTY_AI: Ai = {
  fresh: false,
  stale_reason: null,
  summary_markdown: null,
  agent_summaries: {},
  high: 0,
  med: 0,
  low: 0,
  local_comment_count: 0,
  github_comment_count: 0,
  comments: 0,
  questions: 0,
  notes: 0,
  threads: [],
  findings: [],
  arbiter_dropped: 0,
  arbiter_merged: 0,
  arbiter_unmatched: 0,
  arbiter_regraded: 0,
  not_posted: 0,
  recurring: 0,
  file_risks: [],
  resolved_findings: [],
  dropped_findings: [],
  min_trust_default: "" as Ai["min_trust_default"],
  has_review_json: false,
  eligible_comment_count: 0,
  triage: null,
  checklist: null,
  diagrams: [],
  diagram_presets: [],
  detached: [],
};

function emptyView(tabs: Pick<PageView, "tabs" | "active_tab">): PageView {
  return {
    mode: "branch",
    branch: "",
    base: "",
    input_mode: "normal",
    files: [],
    selected_file: 0,
    current_hunk: null,
    filter: null,
    reviewed_count: 0,
    total_count: 0,
    ai: EMPTY_AI,
    review_bucket_er_dir: "",
    pr: null,
    panels: { left: true, tree: true, right: true },
    theme: "",
    watch_active: false,
    watch_status: { active: false, branch: null, root_path: null },
    worktrees: [],
    projects: [],
    local_branch: null,
    notification: null,
    ...tabs,
  };
}

/**
 * The active tab as the page reads it, built from the resources alone: the
 * tab strip's rows, then each store's fields laid over them in the order the
 * stores load. Null until the tab strip first arrives.
 */
class PageViewStore {
  private tabs = $state<() => Pick<PageView, "tabs" | "active_tab"> | null>(() => null);
  private overlays = $state<ViewOverlay[]>([]);
  private pinned = $state<{ view: PageView | null } | null>(null);
  private last: PageView | null = null;
  private readonly shown = $derived.by(() => {
    if (this.pinned) return this.pinned.view;
    const tabs = this.tabs();
    if (!tabs) return (this.last = null);
    const started = performance.now();
    const built = this.overlays.reduce((view, overlay) => overlay(view), emptyView(tabs));
    const prev = this.last;
    const { view, changed } = shareUnchanged(prev, built);
    this.last = view;
    if (profileEnabled()) {
      profileLogRateLimited("page_view_rebuild", {
        ms: Math.round((performance.now() - started) * 100) / 100,
        changed: changed.join(","),
        files: view.files.length,
        files_kept: countKept(prev?.files, view.files),
      });
    }
    return view;
  });

  get current(): PageView | null {
    return this.shown;
  }

  /** Pins a fixed view in place of the resources' one; stories and tests set it, the app never does. */
  set current(view: PageView | null) {
    this.pinned = { view };
  }

  readTabs(tabs: () => Pick<PageView, "tabs" | "active_tab"> | null): void {
    this.tabs = tabs;
  }

  overlay(overlay: ViewOverlay): void {
    this.overlays = [...this.overlays, overlay];
  }
}

export const pageView = new PageViewStore();
