//! What a front end takes from below the service: the engine's data types and
//! pure helpers, named one by one, and the effects that run in the front
//! end's own process (the highlighter, the file watcher, the editor and
//! clipboard launch, the PR browser open, the copy and export text, the
//! directory browser, the release update, the uninstall, the first-launch
//! notice, the view file and the watched-file reads).
//!
//! A front end's manifest names er-service and er-protocol only (ADDENDUM-08
//! decision 6), so a new engine call from a front end is a line added here,
//! where a reviewer reads it. Each submodule is named after the engine module
//! its items come from; none re-exports a whole module.

pub mod watched;

pub use crate::store_registry::FrontEnd;
pub use er_engine::env_path::init_cli_path;
pub use er_engine::ports::Ports;
pub use er_engine::TabKey;
pub use er_git::Git;

pub fn store_audit(front_end: FrontEnd) {
    crate::store_registry::startup_audit(front_end, &crate::store_registry::registry());
}

pub mod agent_log {
    pub use er_engine::agent_log::{AgentLogEntry, AgentLogSource};
}

pub mod agent_prompt {
    pub use er_engine::agent_prompt::AgentPromptRun;
}

pub mod ai {
    pub use er_core::annotations::AI_ACTION_ELABORATE;
    pub use er_core::dispositions::{DispositionKind, MAX_DISPOSITION_REASON_CHARS};
    pub use er_core::experts::EXPERTS;
    pub use er_core::review::{Confidence, ErFileReview, Finding, InlineLayers, RiskLevel};
    pub use er_core::triage::TriageReview;
    pub use er_engine::ai::{
        count_eligible_github_comments, find_finding_thread_root, list_ai_reviewers, min_trust_for,
        project_visible_findings, strip_diff_links, triage_is_fresh, verdict_primary_str, AiState,
        CommentRef, CommentType, HintType, PanelContent, ReachLevel, ReviewFocus, TriageReach,
        UiAnnotation,
    };

    pub mod annotation_store {
        pub use er_engine::ai::annotation_store::new_annotation_id;
    }

    pub mod review_flow {
        pub use er_engine::ai::review_flow::{FlowDepth, FlowState, FlowTaskProgress, ReviewFlow};
    }
}

pub mod people_needed {
    pub use er_core::people_needed::{people_needed, PeopleNeeded, PeopleNeededInputs};
}

pub mod arena {
    pub use er_core::arena::model::{ArenaRunSummary, ArenaScope, ReviewerRef, Verdict};
    pub use er_engine::arena::{
        AgentGroupStart, ArenaBatchStartParams, ArenaDiffPreview, ArenaRunSnapshot,
        ArenaStartParams,
    };
}

pub mod checkout {
    pub use er_engine::checkout::{resolve_head_checkout, watched_branch};
}

pub mod config {
    pub use er_agent::argv::{effort_display_label, AUTO_EFFORT};
    pub use er_core::file_kinds::FileKindRepoConfig;
    pub use er_core::risk_rules::RiskRules;
    pub use er_engine::config::{
        config_hub_items_for_scope, managed_config_path, resolve_effort, AiHubConfig,
        AiSelectionPart, ConfigFieldValue, ConfigItem, ErConfig, FeatureFlags, InboxConfig,
        SettingsScope, WatchedConfig,
    };
}

pub mod copy_text {
    use er_core::annotations::ErQuestions;
    use er_core::review::ErReview;
    use er_engine::ai::annotation_store;
    use er_store::{Artifact, Loaded};

    pub use er_engine::copy_text::{context, full_file, hunk, line, path, Built, Copied, Cursor};

    pub fn review_json(er_dir: &str) -> Built {
        match er_engine::agent_prompt::stored_text(er_dir, ErReview::FILE) {
            Ok(Loaded::Found(stored)) => sized(stored.value, "review.json"),
            Ok(Loaded::Absent) => Err("No review.json found".into()),
            _ => Err("Failed to read review.json".into()),
        }
    }

    /// The stored bytes of the questions file, named as the store names it.
    pub fn questions_json(er_dir: &str) -> Built {
        let store = er_engine::store_registry::store();
        let scope = er_store::Scope::dir(er_dir).map_err(|e| e.to_string())?;
        let path = annotation_store::path_of::<ErQuestions>(&store, &scope);
        let name = path
            .as_ref()
            .ok()
            .and_then(|path| path.file_name()?.to_str())
            .unwrap_or("annotation file")
            .to_string();
        match annotation_store::questions_text(&store, &scope) {
            Ok(Loaded::Found(stored)) => sized(stored.value, &name),
            Ok(Loaded::Absent) => Err(format!("No {name} found")),
            _ => Err(format!("Failed to read {name}")),
        }
    }

    fn sized(text: String, name: &str) -> Built {
        let notice = format!("Copied {name} ({} bytes)", text.len());
        Ok(Copied { text, notice })
    }
}

pub mod dev_log {
    pub use er_engine::dev_log::{
        enabled, init_filter, parse_env_and_args, shows_all, GROUP_APP, GROUP_ARENA, GROUP_ERP,
        GROUP_PROFILE,
    };
}

pub mod dir_browse {
    pub use er_engine::dir_browse::read_directory;
}

pub mod filter {
    pub use er_core::filter::{parse_filter_expr, FilterRule, FILTER_PRESETS};
}

pub mod first_launch {
    pub use er_engine::first_launch::notice;
}

pub mod git {
    pub use er_core::diff::{
        auto_context, next_context_step, prev_context_step, shows_whole_file, DiffFile, DiffHunk,
        DiffLine, LineType, ProdDiffStats, DEFAULT_CONTEXT_LINES,
    };
    pub use er_git::{
        BlameEnd, BlameRequest, BlameSpan, CommitInfo, FileStatus, GitError, LineAttribution,
        WatchedFile, Worktree,
    };
}

pub mod github {
    pub use er_github::{
        is_github_pr_url, is_pinned_pr_base, parse_github_pr_url, BranchPrProbe, GitHub,
        PendingReview, PrOverviewData, PrRef, RepoSlug, ReviewerStatus,
    };
}

pub mod github_post {
    pub use er_engine::github_post::NO_PR_FOR_COMMENT;
}

pub mod help {
    pub use er_engine::help::ROWS;
}

#[cfg(feature = "highlight")]
pub mod highlight {
    pub use er_engine::highlight::Highlighter;
}

pub mod navigation {
    pub use er_engine::navigation::{
        next_file, next_hunk, next_line, next_unreviewed_file, prev_file, prev_hunk, prev_line,
        FileMove, LineCursor, LineMove,
    };
}

pub mod os_launch {
    use std::sync::Arc;

    pub use crate::os_launch::{copy_to_clipboard, open_editor};

    /// Opens PR `number` in the browser through `github`, on a thread of its
    /// own, so the key that asked never waits on starting `gh` (ADR 0073).
    pub fn open_pr(
        github: Arc<dyn er_github::GitHub>,
        root: &str,
        number: u64,
        slug: Option<String>,
    ) {
        let root = root.to_string();
        std::thread::spawn(move || github.open_pr_in_browser(&root, number, slug.as_deref()));
    }
}

pub mod pr_open_entry {
    pub use er_engine::pr_open_entry::PrOpenFreshness;
}

pub mod preview_key {
    pub use er_engine::preview_key::{file_preview_key, image_mime, preview_context_key};
}

pub mod preview_read {
    pub use er_engine::preview_read::{
        capture_file_preview, capture_image_preview, FilePreviewRequest, PreviewSource,
        MAX_IMAGE_PREVIEW_BYTES,
    };
}

pub mod release_install {
    pub use er_engine::release_install::replace_executable;
}

pub mod release_update {
    pub use er_engine::release_update::{
        checksum_for, load_cached_release, parse_latest_release, save_cached_release,
        self_update_blocker, tui_asset_name, verify_sha256, version_is_newer, LatestRelease,
        CHECKSUMS_ASSET, CHECK_TTL, RELEASES_LATEST_API,
    };
}

pub mod review_export {
    pub use er_engine::review_export::{render, ExportOpts, ExportSource};
}

pub mod review_flow_driver {
    pub use er_engine::review_flow_driver::ReviewFlowResults;
}

/// The desktop audits its own composition: the shared kinds and its app
/// records.
pub mod store_registry {
    pub use crate::store_registry::{registry, startup_audit, Registry};
}

pub mod tab_identity {
    pub use er_engine::tab_identity::{resolve_descriptor, DiffMode, ResolvedTab, TabIdentity};
}

pub mod tabs_record {
    pub use er_engine::tabs_record::{TabDescriptor, TabKind};
}

pub mod task_target {
    pub use er_engine::task_target::BackgroundTaskTarget;
}

pub mod uninstall {
    pub use crate::uninstall::{
        execute, existing_targets, plan, schedule_deferred_removal, UninstallOptions,
        UninstallResult,
    };
}

/// The TUI's view file, `session.json`, in a local tab's bucket (ADR 0068).
pub mod view_file {
    pub use er_engine::session_store::SessionState;

    pub fn load_view_file(er_dir: &str) -> Option<SessionState> {
        let scope = er_store::Scope::dir(er_dir).ok()?;
        er_engine::session_store::load_session(&er_engine::store_registry::store(), &scope)
    }

    /// Saves `session` in the bucket at `er_dir`. A path that names no
    /// bucket saves nothing, as one that loads nothing.
    pub fn save_view_file(er_dir: &str, session: &SessionState) -> anyhow::Result<()> {
        let Ok(scope) = er_store::Scope::dir(er_dir) else {
            return Ok(());
        };
        er_engine::session_store::save_session(
            &er_engine::store_registry::store(),
            &scope,
            session,
        )?;
        Ok(())
    }
}

pub mod visible_files {
    pub use er_core::visible_files::{filtered_reviewed_count, FileListView};
}

#[cfg(feature = "watch")]
pub mod watch {
    pub use er_engine::watch::{FileWatcher, WatchEvent};
}
