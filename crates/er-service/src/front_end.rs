//! What a front end takes from below the service: the engine's data types and
//! pure helpers, named one by one, and the effects that run in the front
//! end's own process (the file watcher, the editor and clipboard launch, the
//! PR browser open, the copy and export text, the release update, the
//! uninstall, the first-launch notice, the view file and the watched-file
//! reads).
//!
//! A front end's manifest names er-service and er-protocol only (ADDENDUM-08
//! decision 6), so a new engine call from a front end is a line added here,
//! where a reviewer reads it. Each submodule is named after the engine module
//! its items come from; none re-exports a whole module.

pub mod quit;
pub mod watched;

pub use crate::store_registry::FrontEnd;
pub use crate::tab_key::TabKey;
pub use er_agent::env_path::init_cli_path;
pub use er_git::Git;
pub use er_github::ports::Ports;
pub use er_github::PendingReview as GithubPendingReview;

pub fn store_audit(front_end: FrontEnd) {
    crate::store_registry::startup_audit(front_end, &crate::store_registry::registry());
}

pub mod agent_log;

pub mod agent_prompt {
    pub use crate::agent_jobs::agent_prompt::AgentPromptRun;
}

pub mod ai {
    pub use er_core::accepted_validation::rows_to_check;
    pub use er_core::ai_state::{
        find_finding_thread_root, min_trust_for, project_visible_findings, strip_diff_links,
        AiState, PanelContent, ReviewFocus,
    };
    pub use er_core::annotations::AI_ACTION_ELABORATE;
    pub use er_core::attach::{detached_items, DetachedItem};
    pub use er_core::comments::{
        count_eligible_github_comments, CommentRef, CommentType, HintType,
    };
    pub use er_core::dispositions::{DispositionKind, MAX_DISPOSITION_REASON_CHARS};
    pub use er_core::experts::list_ai_reviewers;
    pub use er_core::experts::EXPERTS;
    pub use er_core::open_findings::OpenFindings;
    pub use er_core::place::{AnnotationKind, DetachReason, Place, Placement};
    pub use er_core::review::{
        Confidence, ErFileReview, Finding, FindingMark, FixAnchor, InlineLayers, RiskLevel,
    };
    pub use er_core::review_rounds::{RepeatEffect, ReviewRound, ReviewRounds, StepBack};
    pub use er_core::triage::TriageReview;
    pub use er_core::triage::{triage_is_fresh, verdict_primary_str};
    pub use er_core::triage::{ReachLevel, TriageReach};

    pub mod annotation_store {
        pub use er_core::annotations::new_annotation_id;
    }

    pub mod review_flow {
        pub use er_core::review_flow::{FlowDepth, FlowState, FlowTaskProgress, ReviewFlow};
    }
}

pub mod browser_annotations {
    pub use er_core::browser_annotations::{
        AnchorUpdate, AssetError, AssetId, BrowserAnnotation, CapturedGeometry, ImageCapture,
        ImageEvidence, Locator, NewBrowserAnnotation, PageIdentity, PngAsset, Point, Rect,
        Resolution, ResolutionStatus, Size, TargetDescription, TargetKind, TargetLimitation,
        MAX_SCALE,
    };
}

pub mod people_needed {
    pub use crate::people_facts::PeopleFacts;
    pub use er_core::people_needed::{people_needed, PeopleNeeded, PeopleNeededInputs};
}

pub mod arena {
    pub use crate::review_flow::arena::{
        scope_git_mode, AgentGroupStart, ArenaBatchStartParams, ArenaDiffPreview, ArenaRunSnapshot,
        ArenaStartParams,
    };
    pub use er_core::arena::model::{ArenaRunSummary, ArenaScope, ReviewerRef, Verdict};
}

pub mod checkout;

pub mod config {
    #[cfg(any(test, feature = "test-support"))]
    pub use crate::config::save_config_pair_to;
    pub use crate::config::{managed_config_path, CONFIG_LOAD_BANNER};
    pub use er_agent::argv::{effort_display_label, AUTO_EFFORT};
    pub use er_core::config::{
        config_hub_items_for_scope, resolve_effort, AiHubConfig, AiModelConfig, AiProviderConfig,
        AiSelection, AiSelectionPart, ConfigFieldValue, ConfigItem, ErConfig, FeatureFlags,
        InboxConfig, PackageConfig, PeopleNeededConfig, PeopleNeededRepoConfig, RiskRuleProposal,
        SettingsScope, WatchedConfig, RISK_RULE_PATCH_KEY,
    };
    pub use er_core::file_kinds::FileKindRepoConfig;
    pub use er_core::risk_rules::RiskRules;
    #[cfg(any(test, feature = "test-support"))]
    pub use er_store::kinds::risk_rules::CommitRiskRuleProposal;
}

pub mod copy_text {
    use er_core::annotations::ErQuestions;
    use er_core::review::ErReview;
    use er_store::kinds::annotation_store;
    use er_store::{Artifact, Loaded};

    pub use er_core::copy_text::{context, full_file, hunk, line, path, Built, Copied, Cursor};

    pub fn review_json(er_dir: &str) -> Built {
        match crate::agent_jobs::agent_prompt::stored_text(er_dir, ErReview::FILE) {
            Ok(Loaded::Found(stored)) => sized(stored.value, "review.json"),
            Ok(Loaded::Absent) => Err("No review.json found".into()),
            _ => Err("Failed to read review.json".into()),
        }
    }

    /// The stored bytes of the questions file, named as the store names it.
    pub fn questions_json(er_dir: &str) -> Built {
        let store = er_store::layout::store();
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
    pub use crate::dev_log::{
        enabled, init_filter, parse_env_and_args, shows_all, GROUP_APP, GROUP_ARENA, GROUP_PROFILE,
    };
}

pub mod filter;

pub mod first_launch {
    pub use crate::first_launch::{notice, notice_in};
}

pub mod git;

pub mod approval {
    pub use er_core::approval::{approval_covers_older_commit, older_approval_note};
}

pub mod github;

pub mod github_post {
    pub use crate::github_posts::post::NO_PR_FOR_COMMENT;
}

pub mod navigation;

pub mod os_launch;

pub mod pr_open_entry;

pub mod preview_key {
    pub use er_core::preview_key::{file_preview_key, image_mime, preview_context_key};
}

pub mod preview_read {
    pub use er_github::preview_read::{
        capture_file_preview, capture_image_preview, FilePreviewRequest, PreviewSource,
        MAX_IMAGE_PREVIEW_BYTES,
    };
}

pub mod handoff {
    pub use er_core::handoff::{build, HandoffPacket, HANDOFF_MAX_BYTES};
}

pub mod knowledge {
    pub use crate::knowledge::{
        default_branch_head, DocEdit, KnowledgeEditError, KnowledgeRepo, NewDoc, RoutedDoc,
    };
    pub use er_core::knowledge::{
        KnowledgeArtifact, KnowledgeDoc, KnowledgeSource, PendingKind, PendingKnowledge,
    };
}

pub mod release_update {
    pub use er_core::release_update::{
        checksum_for, parse_latest_release, self_update_blocker, tui_asset_name, verify_sha256,
        version_is_newer, LatestRelease, CHECKSUMS_ASSET, CHECK_TTL, RELEASES_LATEST_API,
    };
    pub use er_store::kinds::release_update::{load_cached_release, save_cached_release};
}

pub mod review_export {
    pub use crate::review_export::{render, ExportSource};
    pub use er_core::review_export::ExportOpts;
}

pub mod review_flow_driver {
    pub use crate::review_flow::driver::{EarlierDeepRun, ReviewFlowResults};
}

/// The desktop audits its own composition: the shared kinds and its app
/// records.
pub mod store_registry;

pub mod tab_identity {
    pub use crate::tab_identity::resolve_descriptor;
    pub use er_core::tab_identity::{DiffMode, ResolvedTab, TabIdentity};
}

pub mod tabs_record;

pub mod task_target;

pub mod uninstall;

/// The TUI's view file, `session.json`, in a local tab's bucket (ADR 0068).
pub mod view_file {
    pub use er_core::session::SessionState;

    pub fn load_view_file(er_dir: &str) -> Option<SessionState> {
        let scope = er_store::Scope::dir(er_dir).ok()?;
        er_store::kinds::session::load_session(&er_store::layout::store(), &scope)
    }

    /// Saves `session` in the bucket at `er_dir`. A path that names no
    /// bucket saves nothing, as one that loads nothing.
    pub fn save_view_file(er_dir: &str, session: &SessionState) -> anyhow::Result<()> {
        let Ok(scope) = er_store::Scope::dir(er_dir) else {
            return Ok(());
        };
        er_store::kinds::session::save_session(&er_store::layout::store(), &scope, session)?;
        Ok(())
    }
}

pub mod visible_files;

#[cfg(feature = "watch")]
pub mod watch {
    pub use crate::watch::{FileWatcher, StoreWatcher, WatchEvent};
}
