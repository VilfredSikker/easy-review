import type { BrowserAnnotationList, BrowserDraftView, BrowserNav, DetachedItem, FindingFix, FindingMark, OpenFindingCounts, ReviewRoundLine, StepBackCard } from "./types";

export interface SpanView {
  text: string;
  color: string;
}

export interface Line {
  old_num: number | null;
  new_num: number | null;
  kind: "context" | "add" | "del" | "fold";
  text: string;
  spans?: SpanView[];
}

export type AiAction = "ask" | "elaborate";

export interface ThreadMessage {
  id: string;
  author: string;
  kind: "you" | "human" | "ai";
  timestamp: string;
  body_markdown: string;
  votes_up?: number;
  votes_down?: number;
  origin?: "thread_reply" | "finding_response";
  source?: string;
  editable?: boolean;
  deletable?: boolean;
  ai_action?: AiAction;
}

export interface FindingResponseView {
  id: string;
  author: string;
  kind: "you" | "human" | "ai";
  timestamp: string;
  body_markdown: string;
  origin: "finding_response" | "arbiter";
  editable: boolean;
  deletable: boolean;
}

export interface ThreadView {
  id: string;
  kind: "comment" | "question" | "note";
  file: string;
  line: number;
  line_end?: number | null;
  side?: string;
  source: string;
  stale: boolean;
  detached: boolean;
  unverified: boolean;
  changed_since: boolean;
  resolved: boolean;
  root: ThreadMessage;
  replies: ThreadMessage[];
  promoted_to: string | null;
  github_id?: number | null;
  hunk_index?: number | null;
  old_line?: number | null;
}

export interface HunkView {
  header: string;
  old_start: number;
  old_count: number;
  new_start: number;
  new_count: number;
  lines: Line[];
  threads: ThreadView[];
}

export type FileKind = "production" | "test" | "storybook" | "generated" | "docs";

export type RiskTier = "high" | "med" | "low" | "ai";

export type RiskRuleSource = "project" | "user";

export interface MatchedRiskRule {
  key: string;
  label: string | null;
  source: RiskRuleSource;
}

export interface FileView {
  preview_key?: string;
  path: string;
  status: "added" | "modified" | "deleted" | "renamed" | "copied" | "unmerged";
  old_path?: string | null;
  similarity?: number | null;
  kind?: FileKind;
  additions: number;
  deletions: number;
  reviewed: boolean;
  compacted: boolean;
  risk: "high" | "med" | "low" | null;
  risk_tier?: RiskTier;
  risk_rule?: MatchedRiskRule | null;
  finding_count: number;
  comment_count: number;
  question_count: number;
  hunks: HunkView[];
  is_lazy_stub?: boolean;
  source_index: number;
  cache_key: string;
  delta_key?: string;
  hunks_omitted?: boolean;
  modified_at_ms?: number;
  size_bytes?: number;
}

export interface RelatedFileRef {
  path: string;
  kind: string;
  reason: string;
}

export interface TourFileRef {
  path: string;
  reason: string;
  findingIds: string[];
  related?: RelatedFileRef[];
}

export interface NotificationView {
  message: string;
  seq: number;
  long: boolean;
}

export interface Pillar {
  id: string;
  title: string;
  descriptionMarkdown: string;
  summaryMarkdown?: string;
  importance: number;
  foundation: boolean;
  files: TourFileRef[];
  reviewedCount: number;
  totalCount: number;
}

export interface TourView {
  available: boolean;
  fresh: boolean;
  scope: "pr" | "branch" | "";
  title: string;
  overviewMarkdown: string;
  pillars: Pillar[];
  createdAt?: string;
  diffHash?: string;
}

export interface OtherBucketView {
  view: "pr" | "branch";
  has_triage: boolean;
  has_review: boolean;
  finding_count: number;
  pillar_count: number;
  tour_shared: boolean;
  same_diff: boolean;
}

export interface FilterSuggestionView {
  kind: "kind" | "preset" | "history";
  name: string;
  expr: string;
  files?: number;
}

export interface ExpertInfo {
  id: string;
  label: string;
  description: string;
}

export interface ReviewerInfo {
  kind: string;
  label: string;
  description: string;
}

export type FindingPlace = "original" | "moved" | "outside_hunks" | "unverified" | "detached";

export type Confidence = "confirmed" | "tentative" | "informational" | "dropped";

export interface FlatFinding {
  id: string;
  file: string;
  line: number | null;
  hunk_index: number | null;
  place: FindingPlace;
  original_line: number | null;
  earlier_review: boolean;
  severity: "high" | "med" | "low";
  confidence: Confidence;
  arbiter_verdict?: "kept" | "escalated" | "merged" | "dropped" | null;
  arbiter_rationale?: string | null;
  lens_category: string;
  resolved: boolean;
  expert_label: string | null;
  agent_label: string;
  raised_by: string[];
  providers: string[];
  security_stage: boolean;
  pre_existing: boolean;
  mark: FindingMark | null;
  title: string;
  message_markdown: string;
  promoted_to: string | null;
  thread_id: string | null;
  responses?: FindingResponseView[];
  fix?: FindingFix | null;
  promote_body?: string | null;
}

export interface FileRiskView {
  path: string;
  risk: "high" | "med" | "low";
  risk_reason: string;
  summary: string;
}

export interface TriagePriorityFileView {
  path: string;
  reason: string;
  risk: string;
}

export interface TriageView {
  fresh: boolean;
  first_impression: string;
  verdict_primary: string;
  experts: string[];
  rationale: string;
  confidence: string;
  priority_files: TriagePriorityFileView[];
  files_changed: number;
  approx_risk: string;
  domains: string[];
  reach?: string;
  reach_reason?: string;
  touch_points?: string[];
  guard?: { kind: string; name: string; evidence: string } | null;
  sensitive: { kind: string; evidence: string; note: string }[];
  created_at?: string;
  diff_hash?: string;
  review_update?: TriageReviewUpdate | null;
  people_needed?: PeopleNeededView | null;
}

export interface PeopleNeededView {
  level: "none" | "one" | "two" | "unknown";
  reasons: string[];
  paths_checked: boolean;
}

export interface TriageReviewUpdate {
  approx_risk: string;
  next: "fix" | "check" | "done";
  high: number;
  med: number;
  low: number;
  reviewed_by: string[];
  priority_files: TriagePriorityFileView[];
  created_at: string;
}

export interface ReviewFlowTaskProgress {
  id: string;
  stage: "triage" | "finding" | "verifying";
  lens: string | null;
  label: string;
  purpose: string;
  provider_id: string;
  provider_label: string;
  model_id: string;
  model_label: string;
  status: "waiting" | "queued" | "running" | "done" | "failed" | "cancelled" | "skipped";
  error: string | null;
  background_task_id: string | null;
  round: number | null;
  total_rounds: number | null;
}

export interface ReviewFlowRecord {
  state: "triaging" | "skipped" | "awaiting_confirmation" | "finding" | "verifying" | "done" | "failed" | "cancelled" | "interrupted";
  tasks?: ReviewFlowTaskProgress[];
  depth: "quick" | "standard" | "deep" | null;
  diff_hash: string;
  lenses: string[];
  pending_finders: string[];
  failed_finders: { lens: string; reason: string }[];
  successful_finder_providers: string[];
  successful_arbiter_provider: string | null;
  providers_used: string[];
  verdicts_save_error?: string | null;
  arena_run_id: string | null;
  estimated_cost: number | null;
  estimated_latency_seconds: number | null;
  kept: number;
  dropped: number;
  awaiting_accept: number;
  reason: string | null;
  draining: boolean;
}

export interface ChecklistItemView {
  id: string;
  text: string;
  category: string;
  checked: boolean;
  related_findings: string[];
  related_files: string[];
}

export interface ChecklistView {
  items: ChecklistItemView[];
  fresh: boolean;
}

export interface DiagramPresetView {
  kind: string;
  label: string;
  description: string;
}

export interface DiagramView {
  id: string;
  kind: string;
  title: string;
  prompt: string;
  mermaid: string;
  fresh: boolean;
  created_at: string;
}

export interface Ai {
  fresh: boolean;
  stale_reason: string | null;
  summary_markdown: string | null;
  agent_summaries: Record<string, string>;
  high: number;
  med: number;
  low: number;
  local_comment_count: number;
  github_comment_count: number;
  comments: number;
  questions: number;
  notes: number;
  threads: ThreadView[];
  findings: FlatFinding[];
  arbiter_dropped: number;
  arbiter_merged: number;
  arbiter_unmatched: number;
  arbiter_regraded: number;
  not_posted: number;
  recurring: number;
  round?: ReviewRoundLine | null;
  step_back?: StepBackCard | null;
  file_risks: FileRiskView[];
  resolved_findings: FlatFinding[];
  dropped_findings: FlatFinding[];
  min_trust_default: Confidence;
  review_created_at?: string | null;
  review_diff_hash?: string | null;
  has_review_json: boolean;
  eligible_comment_count: number;
  accepted_to_validate: number;
  triage: TriageView | null;
  checklist: ChecklistView | null;
  diagrams: DiagramView[];
  diagram_presets: DiagramPresetView[];
  open?: OpenFindingCounts;
  detached: DetachedItem[];
}

export interface Pr {
  number: number;
  title: string;
  state: string;
  base: string;
  head: string;
  url: string;
  author: string;
  checks_error: string | null;
}

export interface Panels {
  left: boolean;
  tree: boolean;
  right: boolean;
}

export interface WorktreeRecord {
  path: string;
  branch: string;
  is_current: boolean;
  is_pr: boolean;
  pr_number: number | null;
  is_merged: boolean;
  remote: string | null;
}

export interface BranchInfo {
  name: string;
  upstream: string | null;
  is_current: boolean;
  is_merged: boolean;
  worktree_path: string | null;
  pr_number?: number | null;
}

export interface PrInfo {
  number: number;
  title: string;
  head_ref: string;
  state: "OPEN" | "MERGED" | "CLOSED";
  is_draft: boolean;
  author: string;
  assignees: string[];
  reviewers: string[];
  checks_state: "PASSING" | "FAILING" | "PENDING" | null;
  review_decision: "APPROVED" | "CHANGES_REQUESTED" | "REVIEW_REQUIRED" | null;
  merged_at: string | null;
  approved_by_me: boolean;
  base_ref: string;
  head_oid: string;
  updated_at: string;
}

export interface ProjectView {
  id: string;
  name: string;
  root_path: string;
  remote: string | null;
  remote_only?: boolean;
  is_active: boolean;
  local_branches: BranchInfo[];
  auto_branches: BranchInfo[];
  saved_prs: PrInfo[];
  my_prs: PrInfo[];
  prs_to_review: PrInfo[];
  recent_prs: PrInfo[];
  recently_merged: PrInfo[];
  pr_cache_stale?: boolean;
  pr_cache_age_ms?: number | null;
  auto_triage_max_diff_kb?: number;
  review_ignore_globs?: string[];
  dismissed_prs?: number[];
}

export interface CommitSummary {
  sha: string;
  title: string;
  author: string;
  committed_at: string;
  additions?: number | null;
  deletions?: number | null;
  unpushed?: boolean;
}

export interface TabSummary {
  idx: number;
  label: string;
  kind: "working" | "local_branch" | "remote_pr";
  branch: string | null;
  pr_number: number | null;
  remote: string | null;
  repo_root: string;
  is_active: boolean;
  change_token: string;
  live_branch?: string | null;
  stale?: boolean;
}

export interface CheckSummary {
  name: string;
  status: string;
  conclusion: string;
  url: string | null;
  started_at?: string | null;
  completed_at?: string | null;
  duration_secs?: number | null;
  description?: string | null;
}

export interface GhReviewerSummary {
  reviewer: string;
  is_team: boolean;
  requested: boolean;
  state: string | null;
  commit_oid?: string | null;
  covers_older_commit?: boolean;
}

export interface GhCommentSummary {
  author: string;
  body: string;
  created_at: string;
  url: string;
}

export interface GhReviewSummary {
  author: string;
  state: string;
  body: string;
  submitted_at: string;
}

export interface StackView {
  trunk: string;
  layers: StackLayerView[];
  position: number | null;
  size: number;
  unavailable: string | null;
  retryable: boolean;
  loading: boolean;
  likely_stacked?: boolean;
}

export interface StackLayerView {
  branch: string;
  pr_number: number | null;
  pr_url: string | null;
  state: string;
  is_current: boolean;
  enabled: boolean;
  needs_rebase: boolean;
}

export interface GithubStatusRecord {
  owner: string;
  repo: string;
  number: number;
  url: string;
  state: string;
  is_draft: boolean;
  title: string;
  body: string;
  author: string;
  head_ref: string;
  base_ref: string;
  review_decision: string | null;
  mergeable: string | null;
  labels: string[];
  checks: CheckSummary[];
  comments_count: number;
  reviews_count: number;
  recent_comments: GhCommentSummary[];
  recent_reviews: GhReviewSummary[];
  last_updated: string | null;
  is_authored_by_me: boolean;
  merge_state_status?: string | null;
  head_oid?: string;
  is_cross_repository?: boolean;
  auto_merge_method?: string | null;
  head_branch_exists?: boolean | null;
  repo_merge?: RepoMergeRecord | null;
  in_merge_queue?: boolean;
  base_has_merge_queue?: boolean;
  can_bypass_rules?: boolean;
  created_at?: string | null;
  commit_count?: number;
  reviewers?: GhReviewerSummary[];
}

export interface RepoMergeRecord {
  merge_commit_allowed: boolean;
  squash_merge_allowed: boolean;
  rebase_merge_allowed: boolean;
  delete_branch_on_merge: boolean;
  auto_merge_allowed?: boolean;
  viewer_permission: string | null;
}

export interface ScopeStat {
  files?: number;
  additions: number;
  deletions: number;
}

export interface DiffStale {
  kind: "pr_head" | "base";
  message: string;
  built_from_oid: string;
  latest_oid: string;
  commits_behind?: number;
}

export interface LocalBranchDivergence {
  pr_head_oid: string;
  ahead?: number;
  unstaged_files?: number;
}

export interface PageView {
  preview_context_key?: string;
  mode: "branch" | "unstaged" | "staged" | "history" | "pr" | "conflicts" | "hidden" | "tour";
  commits?: CommitSummary[];
  selected_commit_sha?: string | null;
  unstaged_stat?: ScopeStat;
  staged_stat?: ScopeStat;
  detected_pr_number?: number | null;
  diff_stale?: DiffStale | null;
  pr_diff_head_oid?: string | null;
  built_from_head_oid?: string | null;
  local_branch_divergence?: LocalBranchDivergence | null;
  branch: string;
  base: string;
  input_mode: "normal" | "search" | "comment" | "filter" | "commit" | "confirm";
  files: FileView[];
  selected_file: number;
  current_hunk: number | null;
  filter: string | null;
  reviewed_count: number;
  total_count: number;
  diff_stats?: {
    total: ScopeStat;
    code: ScopeStat;
  };
  ai: Ai;
  review_flow?: ReviewFlowRecord | null;
  review_bucket_er_dir: string;
  pr: Pr | null;
  panels: Panels;
  theme: string;
  features?: FeatureFlagsView;
  display?: DisplayConfigView;
  watch_active: boolean;
  watch_status: WatchStatusRecord;
  worktrees: WorktreeRecord[];
  projects: ProjectView[];
  local_branch: string | null;
  local_branch_checked_out?: boolean;
  notification: NotificationView | null;
  config_load_error?: string | null;
  tabs: TabSummary[];
  active_tab: number;
  browser_annotations?: BrowserAnnotationList;
  browser?: Browser;
  github?: GithubStatusRecord | null;
  stack?: StackView | null;
  agent_commands?: AgentCommandStatus[];
  agent_log?: AgentLogEntry[];
  active_ai_label?: string;
  active_ai_provider_label?: string | null;
  active_ai_model_label?: string | null;
  active_ai_effort?: string | null;
  filter_suggestions?: FilterSuggestionView[];
  background_tasks?: BackgroundTask[];
  inbox_items?: InboxItemView[];
  inbox_unread_count?: number;
  inbox_last_refresh_ms?: number;
  arena_enabled?: boolean;
  active_arena_run?: string | null;
  arena_runs?: import("./types/arena").ArenaRunSummary[];
  tour?: TourView;
  other_bucket?: OtherBucketView | null;
  background_arena_runs?: import("./types/arena").ArenaRunSummary[];
  app_version?: string;
}

export interface InboxTargetView {
  project_id?: string | null;
  repo_root?: string | null;
  remote?: string | null;
  pr_number?: number | null;
  branch?: string | null;
  url?: string | null;
}

export interface InboxItemView {
  id: string;
  kind: string;
  severity: string;
  title: string;
  body: string;
  source: string;
  target: InboxTargetView;
  created_at_ms: number;
  read_at_ms?: number | null;
  dedupe_key: string;
  category?: string;
}

export interface BackgroundTask {
  id: string;
  kind: string;
  label: string;
  target_label: string;
  scope: string;
  repo_root: string;
  branch_label: string;
  pr_number?: number | null;
  remote_repo?: string | null;
  status: string;
  error?: string | null;
  started_at_ms: number;
  finished_at_ms?: number | null;
  debug_log_path?: string | null;
}

export interface WatchStatusRecord {
  active: boolean;
  branch: string | null;
  root_path: string | null;
}

export interface AgentCommandStatus {
  name: string;
  status: string;
  error?: string | null;
  started_at_ms?: number | null;
  finished_at_ms?: number | null;
}

export interface AgentLogEntry {
  command_name: string;
  source: string;
  text: string;
}

export interface AiModelInfo {
  id: string;
  label: string;
  is_selected: boolean;
  description?: string | null;
  cost_per_1k_in?: number | null;
  cost_per_1k_out?: number | null;
  avg_latency_ms?: number | null;
  effort_levels: string[];
  discovered?: boolean;
  args?: string | null;
}

export interface AiProviderInfo {
  id: string;
  label: string;
  models: AiModelInfo[];
  is_selected: boolean;
  family?: string | null;
  has_models_command?: boolean;
  command?: string | null;
  args?: string | null;
  models_command?: string | null;
}

export interface ReviewModelRef {
  provider_id: string;
  model_id: string;
}

export interface ReviewModelGroups {
  fast: ReviewModelRef[];
  standard: ReviewModelRef[];
  advanced: ReviewModelRef[];
}

export interface Browser {
  url: string;
  layout: "hidden" | "split" | "fullscreen";
  split_ratio: number;
  annotate_mode: boolean;
  show_tooltips: boolean;
  nav: BrowserNav;
  annotation_input_isolated: boolean;
  draft?: BrowserDraftView | null;
}

export type {
  ArenaConfig,
  ArenaFinding,
  ArenaRun,
  ArenaRunView,
  ArenaRunSummary,
  ArenaScope,
  ArenaSeverity,
  Ballot,
  FunnelStages,
  MatrixRow,
  Reviewer,
  RunStatus,
  Verdict,
  Vote,
} from "./types/arena";

export type ConfigFieldValue = boolean | string | number;

export type ConfigHubField =
  | { kind: "section"; title: string }
  | {
      kind: "bool";
      key: string;
      label: string;
      description: string;
      value: boolean;
    }
  | {
      kind: "cycle";
      key: string;
      label: string;
      description: string;
      options: string[];
      value: string;
    }
  | {
      kind: "text";
      key: string;
      label: string;
      description: string;
      placeholder: string;
      value: string;
      strict: boolean;
    }
  | { kind: "listEntry"; key: string; label: string; index: number }
  | { kind: "listAdd"; key: string; label: string };

export type SettingsTab = "general" | "ai" | "review" | "projects" | "terminal";

export interface RefreshAiModelsResponse {
  providers: AiProviderInfo[];
  errors: string[];
}

export interface RiskRuleView {
  pattern: string;
  tier: string;
  readable: boolean;
  label: string | null;
  source: RiskRuleSource;
  fileCount: number;
}

export interface RiskFileView {
  path: string;
  tier: RiskTier;
  rule: MatchedRiskRule | null;
}

export interface RiskRulesView {
  repo: string;
  version: number;
  rules: RiskRuleView[];
  default: RiskTier;
}

export interface RiskFilesView {
  rules: RiskRuleView[];
  files: RiskFileView[];
}

export interface SettingsView {
  general: ConfigHubField[];
  app: ConfigHubField[];
  terminal: ConfigHubField[];
}

export interface GetConfigHubResponse {
  settings: SettingsView;
  providers: AiProviderInfo[];
  reviewModels: ReviewModelGroups;
  activeEffort: string | null;
  warnings?: string[];
  familyOptions?: string[];
}

export interface FeatureFlagsView {
  viewBranch: boolean;
  viewUnstaged: boolean;
  viewStaged: boolean;
  viewHistory: boolean;
  viewConflicts: boolean;
  viewHidden: boolean;
  viewTour: boolean;
}

export interface DisplayConfigView {
  lineNumbers: boolean;
  wrapLines: boolean;
  splitDiff: boolean;
  tabWidth: number;
}
