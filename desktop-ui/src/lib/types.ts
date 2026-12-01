export interface SpanSnapshot {
  text: string;
  color: string;
}

export interface LineSnapshot {
  old_num: number | null;
  new_num: number | null;
  kind: "context" | "add" | "del" | "fold";
  text: string;
  spans?: SpanSnapshot[];
}

export type AiAction = "ask" | "elaborate";

export interface ThreadMessage {
  id: string;
  author: string;
  kind: "you" | "human" | "ai";
  timestamp: string;
  body_markdown: string;
  origin?: "thread_reply" | "finding_response";
  source?: string;
  synced?: boolean;
  editable?: boolean;
  deletable?: boolean;
  ai_action?: AiAction;
}

export interface FindingResponseSnapshot {
  id: string;
  author: string;
  kind: "you" | "human" | "ai";
  timestamp: string;
  body_markdown: string;
  origin: "finding_response" | "arbiter";
  editable: boolean;
  deletable: boolean;
}

export interface ThreadSnapshot {
  id: string;
  kind: "comment" | "question" | "note";
  file: string;
  line: number;
  line_end?: number | null;
  side?: string;
  source: string;
  synced: boolean;
  stale: boolean;
  resolved: boolean;
  root: ThreadMessage;
  replies: ThreadMessage[];
  promoted_to: string | null;
}

export interface HunkSnapshot {
  header: string;
  old_start: number;
  old_count: number;
  new_start: number;
  new_count: number;
  lines: LineSnapshot[];
  threads: ThreadSnapshot[];
}

export type FileKind = "production" | "test" | "storybook" | "generated" | "docs";

export type RiskTier = "high" | "med" | "low" | "ai";

export type RiskRuleSource = "project" | "user";

export interface MatchedRiskRule {
  key: string;
  label: string | null;
  source: RiskRuleSource;
}

export interface FileSnapshot {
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
  hunks: HunkSnapshot[];
  is_lazy_stub?: boolean;
  source_index: number;
  cache_key: string;
  delta_key?: string;
  hunks_omitted?: boolean;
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

export interface NotificationSnapshot {
  message: string;
  seq: number;
  long: boolean;
}

export interface PillarSnapshot {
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

export interface TourSnapshot {
  available: boolean;
  fresh: boolean;
  scope: "pr" | "branch" | "";
  title: string;
  overviewMarkdown: string;
  pillars: PillarSnapshot[];
  createdAt?: string;
  diffHash?: string;
}

export interface OtherBucketSnapshot {
  view: "pr" | "branch";
  has_triage: boolean;
  has_review: boolean;
  finding_count: number;
  pillar_count: number;
  tour_shared: boolean;
  same_diff: boolean;
}

export interface FilterSuggestionSnapshot {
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

export type Confidence = "confirmed" | "tentative" | "informational" | "dropped";

export interface FlatFinding {
  id: string;
  file: string;
  line: number | null;
  hunk_index: number | null;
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
  title: string;
  message_markdown: string;
  promoted_to: string | null;
  thread_id: string | null;
  responses?: FindingResponseSnapshot[];
}

export interface FileRiskSnapshot {
  path: string;
  risk: "high" | "med" | "low";
  risk_reason: string;
  summary: string;
}

export interface TriagePriorityFileSnapshot {
  path: string;
  reason: string;
  risk: string;
}

export interface TriageSnapshot {
  fresh: boolean;
  first_impression: string;
  verdict_primary: string;
  experts: string[];
  rationale: string;
  confidence: string;
  priority_files: TriagePriorityFileSnapshot[];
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
}

export interface TriageReviewUpdate {
  approx_risk: string;
  next: "fix" | "check" | "done";
  high: number;
  med: number;
  low: number;
  reviewed_by: string[];
  priority_files: TriagePriorityFileSnapshot[];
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

export interface ReviewFlowSnapshot {
  state: "triaging" | "skipped" | "awaiting_confirmation" | "finding" | "verifying" | "done" | "failed" | "cancelled";
  tasks?: ReviewFlowTaskProgress[];
  depth: "quick" | "standard" | "deep" | null;
  diff_hash: string;
  lenses: string[];
  pending_finders: string[];
  failed_finders: { lens: string; reason: string }[];
  successful_finder_providers: string[];
  successful_arbiter_provider: string | null;
  providers_used: string[];
  arena_run_id: string | null;
  estimated_cost: number | null;
  estimated_latency_seconds: number | null;
  kept: number;
  dropped: number;
  awaiting_accept: number;
  reason: string | null;
  draining: boolean;
}

export interface ChecklistItemSnapshot {
  id: string;
  text: string;
  category: string;
  checked: boolean;
  related_findings: string[];
  related_files: string[];
}

export interface ChecklistSnapshot {
  items: ChecklistItemSnapshot[];
  fresh: boolean;
}

export interface DiagramPresetSnapshot {
  kind: string;
  label: string;
  description: string;
}

export interface DiagramSnapshot {
  id: string;
  kind: string;
  title: string;
  prompt: string;
  mermaid: string;
  fresh: boolean;
  created_at: string;
}

export interface AiSnapshot {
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
  unpushed: number;
  threads: ThreadSnapshot[];
  findings: FlatFinding[];
  arbiter_dropped: number;
  arbiter_merged: number;
  arbiter_unmatched: number;
  arbiter_regraded: number;
  file_risks: FileRiskSnapshot[];
  resolved_findings: FlatFinding[];
  dropped_findings: FlatFinding[];
  min_trust_default: Confidence;
  review_created_at?: string | null;
  review_diff_hash?: string | null;
  has_review_json: boolean;
  eligible_comment_count: number;
  triage: TriageSnapshot | null;
  checklist: ChecklistSnapshot | null;
  diagrams: DiagramSnapshot[];
  diagram_presets: DiagramPresetSnapshot[];
}

export interface PrSnapshot {
  number: number;
  title: string;
  state: string;
  base: string;
  head: string;
  url: string;
  author: string;
}

export interface Panels {
  left: boolean;
  tree: boolean;
  right: boolean;
}

export interface WorktreeSnapshot {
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

export interface ProjectSnapshot {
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
  auto_triage?: boolean;
  auto_triage_own_prs?: boolean;
  auto_triage_when?: string;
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

export interface StackSnapshot {
  trunk: string;
  layers: StackLayerSnapshot[];
  position: number | null;
  size: number;
  unavailable: string | null;
  retryable: boolean;
  loading: boolean;
  likely_stacked?: boolean;
}

export interface StackLayerSnapshot {
  branch: string;
  pr_number: number | null;
  pr_url: string | null;
  state: string;
  is_current: boolean;
  enabled: boolean;
  needs_rebase: boolean;
}

export interface GithubStatusSnapshot {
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
  repo_merge?: RepoMergeSnapshot | null;
  in_merge_queue?: boolean;
  base_has_merge_queue?: boolean;
  can_bypass_rules?: boolean;
  created_at?: string | null;
  commit_count?: number;
  reviewers?: GhReviewerSummary[];
}

export interface RepoMergeSnapshot {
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

export interface DiffStaleSnapshot {
  kind: "pr_head" | "base";
  message: string;
  built_from_oid: string;
  latest_oid: string;
  commits_behind?: number;
}

export interface LocalBranchDivergenceSnapshot {
  pr_head_oid: string;
  ahead?: number;
  unstaged_files?: number;
}

export interface AppSnapshot {
  preview_context_key?: string;
  mode: "branch" | "unstaged" | "staged" | "history" | "pr" | "conflicts" | "hidden" | "tour";
  commits?: CommitSummary[];
  selected_commit_sha?: string | null;
  unstaged_stat?: ScopeStat;
  staged_stat?: ScopeStat;
  detected_pr_number?: number | null;
  diff_stale?: DiffStaleSnapshot | null;
  pr_diff_head_oid?: string | null;
  local_branch_divergence?: LocalBranchDivergenceSnapshot | null;
  branch: string;
  base: string;
  input_mode: "normal" | "search" | "comment" | "filter" | "commit" | "confirm";
  files: FileSnapshot[];
  selected_file: number;
  current_hunk: number | null;
  filter: string | null;
  reviewed_count: number;
  total_count: number;
  diff_stats?: {
    total: ScopeStat;
    code: ScopeStat;
  };
  ai: AiSnapshot;
  review_flow?: ReviewFlowSnapshot | null;
  review_bucket_er_dir: string;
  pr: PrSnapshot | null;
  panels: Panels;
  theme: string;
  features?: FeatureFlagsSnapshot;
  display?: DisplayConfigSnapshot;
  watch_active: boolean;
  watch_status: WatchStatusSnapshot;
  worktrees: WorktreeSnapshot[];
  projects: ProjectSnapshot[];
  local_branch: string | null;
  local_branch_checked_out?: boolean;
  notification: NotificationSnapshot | null;
  config_load_error?: string | null;
  tabs: TabSummary[];
  active_tab: number;
  ui_annotations?: UiAnnotation[];
  browser?: BrowserSnapshot;
  github?: GithubStatusSnapshot | null;
  stack?: StackSnapshot | null;
  bg_loading: LoadingFlags;
  agent_commands?: AgentCommandStatus[];
  agent_log?: AgentLogEntry[];
  active_ai_label?: string;
  active_ai_provider_label?: string | null;
  active_ai_model_label?: string | null;
  active_ai_effort?: string | null;
  filter_suggestions?: FilterSuggestionSnapshot[];
  background_tasks?: BackgroundTaskSnapshot[];
  inbox_items?: InboxItemSnapshot[];
  inbox_unread_count?: number;
  inbox_last_refresh_ms?: number;
  arena_enabled?: boolean;
  active_arena_run?: string | null;
  arena_runs?: import("./types/arena").ArenaRunSummary[];
  tour?: TourSnapshot;
  other_bucket?: OtherBucketSnapshot | null;
  background_arena_runs?: import("./types/arena").ArenaRunSummary[];
  app_version?: string;
}

export interface InboxTargetSnapshot {
  project_id?: string | null;
  repo_root?: string | null;
  remote?: string | null;
  pr_number?: number | null;
  branch?: string | null;
  url?: string | null;
}

export interface InboxItemSnapshot {
  id: string;
  kind: string;
  severity: string;
  title: string;
  body: string;
  source: string;
  target: InboxTargetSnapshot;
  created_at_ms: number;
  read_at_ms?: number | null;
  dedupe_key: string;
  category?: string;
}

export interface BackgroundTaskSnapshot {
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
  recent_log?: AgentLogEntry[];
  debug_log_path?: string | null;
}

export interface WatchStatusSnapshot {
  active: boolean;
  branch: string | null;
  root_path: string | null;
}

export interface LoadingFlags {
  pr_list: boolean;
  gh_status: boolean;
  gh_comments: boolean;
  tab_diff?: boolean;
}

export interface AgentCommandStatus {
  name: string;
  status: string;
  error?: string | null;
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

export interface PollResponse {
  revision: number;
  content_revision: number;
  chrome_revision: number;
  chrome_only: boolean;
  snapshot: AppSnapshot | null;
}

export interface BrowserSnapshot {
  url: string;
  layout: "hidden" | "split" | "fullscreen";
  split_ratio: number;
  annotate_mode: boolean;
  show_tooltips: boolean;
}

export interface UiAnnotation {
  id: string;
  url: string;
  selector: string | null;
  box_x: number;
  box_y: number;
  box_w: number;
  box_h: number;
  viewport_w: number;
  viewport_h: number;
  text: string;
  timestamp: string;
  author: string;
  screenshot_path: string | null;
  stale: boolean;
  element_context?: string | null;
  dom_context?: UiDomContext | null;
}

export interface UiDomContext {
  selector?: string | null;
  summary?: string | null;
  node?: UiDomNodeContext | null;
  rect?: { left: number; top: number; width: number; height: number } | null;
  parent_chain?: UiDomNodeContext[];
  nearby_text?: string | null;
  outer_html?: string | null;
}

export type {
  ArenaConfig,
  ArenaFinding,
  ArenaRun,
  ArenaRunSnapshot,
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

export interface UiDomNodeContext {
  tag?: string | null;
  id?: string | null;
  classes?: string[];
  role?: string | null;
  aria_label?: string | null;
  text?: string | null;
  attrs?: Record<string, string | null>;
}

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

export interface RiskRuleSnapshot {
  pattern: string;
  tier: string;
  readable: boolean;
  label: string | null;
  source: RiskRuleSource;
  fileCount: number;
}

export interface RiskFileSnapshot {
  path: string;
  tier: RiskTier;
  rule: MatchedRiskRule | null;
}

export interface ImportanceRuleSnapshot {
  matcher: string;
  tier: string;
}

export interface ImportanceFileSnapshot {
  path: string;
  tier: string;
  matchedRule: string | null;
}

export interface DesktopSettingsSnapshot {
  general: ConfigHubField[];
  app: ConfigHubField[];
  terminal: ConfigHubField[];
  agentEffort: string;
  repoRoot: string;
  riskRepo: string;
  riskRules: RiskRuleSnapshot[];
  riskDefault: RiskTier;
  riskFiles: RiskFileSnapshot[];
  importanceRules: ImportanceRuleSnapshot[];
  importanceDefault: string;
  importanceFiles: ImportanceFileSnapshot[];
}

export interface GetConfigHubResponse {
  settings: DesktopSettingsSnapshot;
  providers: AiProviderInfo[];
  reviewModels: ReviewModelGroups;
  activeEffort: string | null;
  warnings?: string[];
  familyOptions?: string[];
}

export interface FeatureFlagsSnapshot {
  viewBranch: boolean;
  viewUnstaged: boolean;
  viewStaged: boolean;
  viewHistory: boolean;
  viewConflicts: boolean;
  viewHidden: boolean;
  viewTour: boolean;
}

export interface DisplayConfigSnapshot {
  lineNumbers: boolean;
  wrapLines: boolean;
  splitDiff: boolean;
  tabWidth: number;
}
