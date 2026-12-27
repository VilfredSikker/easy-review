//! The Workspace actor: commands in, events out, one actor per repo/worktree.
//!
//! The actor owns the workspace state for one repository. A command names what
//! to do; the actor reads that state on its own thread, hands any subprocess
//! work to an effect thread through [`WorkspaceDeps::ports`], and applies the
//! typed result back on the actor thread. Readers never touch the state: the
//! actor publishes an immutable [`WorkspaceView`] per revision behind an
//! `RwLock<Arc<_>>`, and [`WorkspaceHandle::view`] clones the current one.
//!
//! The engine dependency is deliberately headless (`default-features =
//! false`): the actor is the seam the desktop and the TUI will share, so it
//! must not pull a front end into the build.
//!
//! See ADR 0067 for the crate graph and the actor's position in it.

pub mod activity;
mod actor;
pub mod agent_jobs;
mod ai_extras;
mod ai_labels;
pub mod analytics;
pub mod analytics_resource;
mod annotations;
mod annotations_resource;
pub mod app_records;
mod app_registry;
pub mod arch;
pub mod arena;
mod ask_context;
pub mod backoff;
pub mod browser_annotations;
pub mod card_asks;
mod changed_since;
pub mod config;
mod content;
mod deps;
pub mod dev_log;
mod diff_resource;
mod diff_reuse;
mod effect;
mod error;
mod file_texts;
pub mod finding_fix;
mod finding_writes;
mod first_launch;
mod flow_view;
mod flows;
mod freshness;
pub mod front_end;
mod github_comments;
pub mod github_posts;
mod github_sync;
mod guard;
mod handle;
pub mod headless;
mod history;
mod host;
mod hunks;
mod job_rows;
mod jobs;
pub mod knowledge;
pub mod knowledge_prompt;
mod log_resource;
pub mod memory_page;
mod memory_prompt;
mod memory_rule;
mod model_discovery;
mod os_launch;
mod pending_review;
mod people_facts;
pub mod pr_actions;
pub mod pr_bot;
mod pr_posts;
mod pr_resource;
mod pr_stack;
mod protocol;
mod recent_prs;
mod repo_findings;
pub mod repo_marks;
pub mod repo_profile;
mod review_export;
pub mod review_flow;
mod review_json;
mod reviewed_resource;
pub mod risk_reload;
mod run_worker;
pub mod runs;
mod settings;
mod settings_wire;
pub mod setup;
mod sidecar_reload;
pub mod store_registry;
mod tab_ai;
pub mod tab_commands;
mod tab_identity;
mod tab_key;
mod tab_pr;
mod tab_refresh;
pub mod tasks;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod uninstall;
#[cfg(feature = "watch")]
mod watch;
mod workspace;
mod worktree;

pub use actor::spawn;
pub use ai_extras::{AiExtras, OtherBucketFacts};
pub use ai_labels::{ai_labels, AiLabels};
pub use annotations_resource::{
    annotations_resource, annotations_version, open_findings, tour_resource,
};
pub use app_registry::{
    live_tab_row, resolve_tab_key, same_pr, tabs_resource, wire_tab_key, AppCommand, AppRegistry,
    CachedPr, TabEntry, TabsView,
};
pub use ask_context::{ask_raw_diff, ask_scope};
pub use browser_annotations::{
    browser_annotations_version, BrowserAnnotationWrite, BrowserSection, BrowserState,
};
pub use content::{
    refused_as_moved, AiSection, DiffMeta, DiffOids, DiffSection, FreshnessSection, HistorySection,
    PrSection, ReviewedSection, ScopeStats, SidecarStamp, TabContent,
};
pub use deps::WorkspaceDeps;
pub use diff_resource::{
    diff_load_error, diff_resource, diff_version, file_rule_tables, listed_files, DiffInputs,
};
pub use effect::{descriptor_bucket, tab_bucket};
pub use er_core::clock;
pub use er_core::config::{RepoSetupConfig, RepoSetupPatch};
pub use er_core::freshness::{BaseBehind, Divergence, Freshness, RemoteTips};
pub use er_core::github_feedback::FEEDBACK_FLOW;
pub use error::{WorkspaceError, REPLY_TIMEOUT};
pub use flow_view::{
    current_review_diff, flow_context, review_flow_inputs, review_raw_diff, review_rules,
};
pub use flows::{acceptance_target, read_flow_run};
pub use github_comments::{edit_message, EARLIER_VERSION_POSTED};
pub use handle::WorkspaceHandle;
pub use host::{ReplyReceiver, ServiceHost};
pub use hunks::{file_hunks, read_hunks, HunkRead};
pub use job_rows::{job_rows, run_status, JobRows};
pub use log_resource::{log_resource, log_version, LogCache};
pub use pending_review::{read_pending_review, NO_REVIEWED_HEAD, OWN_PR_APPROVAL_REFUSED};
pub use people_facts::PeopleFacts;
pub use pr_posts::{review_write_message, with_review_hints};
pub use pr_resource::{pr_resource, pr_version};
pub use pr_stack::StackRead;
pub use protocol::{
    AcceptanceDiff, AnnotationKind, AnnotationTarget, ArenaCommand, ArenaContext, Command, Event,
    FlowCommand, FlowContext, JobOutcome, OpenTarget, PrActionRequest, PrRef, Reply,
    ReviewArtifact, ReviewEvent, ReviewLineTarget, SyncSource, TabContext, WorkspaceTarget,
};
pub use repo_findings::RepoFindingsCache;
pub use review_json::review_json_resource;
pub use reviewed_resource::{
    content_view, painted_view_matches, reviewed_resource, reviewed_version,
};
pub use run_worker::{catching_panics, FlowRequest, RunReceiver, RunRequest};
pub use settings::{spawn_settings, SettingsCommand, SettingsHandle, SettingsReply, SettingsView};
pub use settings_wire::{risk_resource, settings_command, settings_resource};
pub use tab_pr::stack_source_of;
pub use tab_refresh::Reattachment;
pub use tasks::{Finished, Launch, TaskClock, TaskHooks, TaskHost};
pub use workspace::{LiveArenaRun, LiveReviewFlow, LoadError, WorkspaceView};

#[cfg(test)]
mod agent_runtime_tests;
#[cfg(test)]
mod flow_providers_tests;
#[cfg(test)]
mod flow_tests;
#[cfg(test)]
mod job_tests;
#[cfg(test)]
mod run_tests;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod task_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod content_tests;
