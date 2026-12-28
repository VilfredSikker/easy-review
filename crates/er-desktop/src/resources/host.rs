//! The dispatch from each key to its owner, and the versions the relay
//! compares. Only the service build has owners to ask.

use std::collections::BTreeMap;
use std::sync::Arc;

use er_service::front_end::config::InboxConfig;

use er_protocol::{
    Ack, AvailableBranches, AvailablePrs, Command, ErError, ErErrorKind, Resource, ResourceChanged,
    ResourceKey, ResourceVersion, Versioned,
};
use er_service::front_end::TabKey;

use crate::state::DesktopState;
use er_service::app_records::{AppOwner, SidebarOwner};

pub fn fetch(desktop: &DesktopState, key: ResourceKey) -> Result<Versioned<Resource>, ErError> {
    let (version, value) = match &key {
        ResourceKey::Tabs => super::tabs::tabs(desktop),
        ResourceKey::Projects => {
            let (version, projects) = sidebar(desktop).projects();
            (version, Resource::Projects(projects))
        }
        ResourceKey::Branches { project } => {
            let (version, branches) = sidebar(desktop).branches(project);
            (version, Resource::Branches(branches))
        }
        ResourceKey::AvailableBranches { project } => {
            let git = &*desktop.ports.git;
            let branches = desktop
                .app_owner
                .available_branches(git, project)
                .map_err(|message| failed(project, message))?;
            (
                0,
                Resource::AvailableBranches(AvailableBranches { branches }),
            )
        }
        ResourceKey::Settings => settings(desktop),
        ResourceKey::Risk { key } => risk(desktop, key)?,
        ResourceKey::Prs { remote } => {
            let (version, prs) = sidebar(desktop).prs(remote);
            (version, Resource::Prs(prs))
        }
        ResourceKey::Worktrees { root } => {
            let (version, worktrees) = sidebar(desktop).worktrees(root);
            (version, Resource::Worktrees(worktrees))
        }
        ResourceKey::Analytics {
            remote,
            window_days,
        } => {
            let (version, analytics) = sidebar(desktop).analytics(remote, *window_days);
            (version, Resource::Analytics(analytics))
        }
        ResourceKey::Memory { remote } => {
            let (version, memory) = sidebar(desktop).memory(remote);
            (version, Resource::Memory(memory))
        }
        ResourceKey::Inbox => {
            let (version, inbox) = sidebar(desktop).inbox();
            (version, Resource::Inbox(inbox))
        }
        ResourceKey::AvailablePrs { project } => {
            let prs = desktop
                .app_owner
                .available_prs(project)
                .map_err(|message| failed(project, message))?;
            let prs = prs
                .iter()
                .map(|pr| er_service::app_records::app_owner::pr_row(pr, None))
                .collect();
            (0, Resource::AvailablePrs(AvailablePrs { prs }))
        }
        ResourceKey::Session => {
            let (version, session) =
                super::session::session(desktop, &desktop.service.settings().view());
            (version, Resource::Session(Box::new(session)))
        }
        ResourceKey::Panels => {
            let (version, panels) = super::session::panels(desktop);
            (version, Resource::Panels(panels))
        }
        ResourceKey::View { tab } => super::tabs::view(desktop, *tab)?,
        ResourceKey::Diff { tab } => super::diff::diff(desktop, *tab)?,
        ResourceKey::Hunks { tab, path, hash } => super::hunks::hunks(desktop, *tab, path, hash)?,
        ResourceKey::Reviewed { tab } => super::reviewed::reviewed(desktop, *tab)?,
        ResourceKey::FilePreview { tab, path, context } => {
            super::preview::file_preview(desktop, *tab, path, context)?
        }
        ResourceKey::ImagePreview { tab, path, context } => {
            super::preview::image_preview(desktop, *tab, path, context)?
        }
        ResourceKey::DiffPaths { tab } => super::preview::diff_paths(desktop, *tab)?,
        ResourceKey::Annotations { tab } => super::annotations::annotations(desktop, *tab)?,
        ResourceKey::BrowserAnnotations { tab } => {
            super::browser_annotations::browser_annotations(desktop, *tab)?
        }
        ResourceKey::BrowserAsset { tab, asset_id } => {
            super::browser_annotations::browser_asset(desktop, *tab, asset_id)?
        }
        ResourceKey::Log { tab } => super::log::log(desktop, *tab)?,
        ResourceKey::Jobs => super::jobs::jobs(desktop),
        ResourceKey::TaskLog { id } => (
            0,
            Resource::TaskLog(er_protocol::TaskLog {
                lines: desktop.service.tasks().log(id),
            }),
        ),
        ResourceKey::ReviewJson { tab } => super::annotations::review_json(desktop, *tab)?,
        ResourceKey::ReviewRevisions { tab } => {
            super::annotations::review_revisions(desktop, *tab)?
        }
        ResourceKey::ArenaEstimate { tab, plan } => super::arena::estimate(desktop, *tab, plan)?,
        ResourceKey::ArenaRuns { tab } => super::arena::runs(desktop, *tab)?,
        ResourceKey::ArenaRun { tab, run_id } => super::arena::run(desktop, *tab, run_id)?,
        ResourceKey::Pr { tab } => super::pr::pr(desktop, *tab)?,
        ResourceKey::PrStatus { remote, number } => super::pr::pr_status(desktop, remote, *number),
        ResourceKey::PendingReview { tab } => super::github_writes::pending_review(desktop, *tab)?,
        ResourceKey::ReviewFlowRun {
            tab,
            er_dir,
            run_id,
        } => super::flows::run(desktop, *tab, er_dir, run_id)?,
        ResourceKey::RepoSetup { root } => super::setup::repo_setup(desktop, root),
        ResourceKey::Knowledge { remote, root } => {
            super::knowledge::knowledge(desktop, remote, root)
        }
        ResourceKey::Activity { remote } => super::activity::activity(desktop, remote),
        ResourceKey::ArchMap { remote, root } => super::arch::map(desktop, remote, root),
        ResourceKey::ArchOverlay { remote, root, pr } => {
            super::arch::overlay(desktop, remote, root, *pr)
        }
        ResourceKey::ArchFiles {
            remote,
            root,
            query,
        } => super::arch::files(desktop, remote, root, query),
        ResourceKey::ArchPart { remote, root, part } => {
            super::arch::inside(desktop, remote, root, part)
        }
        ResourceKey::RepoFindings { remote } => {
            super::repo_findings::repo_findings(desktop, remote)
        }
        ResourceKey::RepoHead { root } => super::repo_head::repo_head(desktop, root),
    };
    Ok(Versioned {
        key,
        version: ResourceVersion(version),
        value,
    })
}

/// Each key's content, in the order asked. The unparsed files the keys ask
/// for are parsed first, one parse per tab.
pub fn fetch_all(
    desktop: &DesktopState,
    keys: Vec<ResourceKey>,
) -> Result<Vec<Versioned<Resource>>, ErError> {
    super::hunks::parse_asked(desktop, &keys);
    keys.into_iter().map(|key| fetch(desktop, key)).collect()
}

/// `key`'s version, read without building its content.
pub fn version(desktop: &DesktopState, key: ResourceKey) -> Result<ResourceVersion, ErError> {
    let version = match &key {
        ResourceKey::Tabs => super::tabs::tabs_version(desktop),
        ResourceKey::Projects => sidebar(desktop).projects().0,
        ResourceKey::Branches { project } => sidebar(desktop).branches(project).0,
        // Computed on each read, or immutable under their key, so they never
        // have a newer version to announce.
        ResourceKey::AvailableBranches { .. }
        | ResourceKey::AvailablePrs { .. }
        | ResourceKey::Hunks { .. }
        | ResourceKey::FilePreview { .. }
        | ResourceKey::ImagePreview { .. }
        | ResourceKey::DiffPaths { .. }
        | ResourceKey::ReviewJson { .. }
        | ResourceKey::ReviewRevisions { .. }
        | ResourceKey::BrowserAsset { .. }
        | ResourceKey::ArenaEstimate { .. }
        | ResourceKey::ArenaRuns { .. }
        | ResourceKey::ArenaRun { .. }
        | ResourceKey::PendingReview { .. }
        | ResourceKey::ReviewFlowRun { .. }
        | ResourceKey::TaskLog { .. } => 0,
        ResourceKey::Prs { remote } => sidebar(desktop).prs(remote).0,
        ResourceKey::RepoSetup { .. } => desktop.service.repo_setups().revision(),
        ResourceKey::Analytics {
            remote,
            window_days,
        } => sidebar(desktop).analytics(remote, *window_days).0,
        ResourceKey::Knowledge { remote, root } => super::knowledge::version(desktop, remote, root),
        ResourceKey::Activity { remote } => super::activity::version(desktop, remote),
        ResourceKey::ArchMap { remote, root } => super::arch::map_version(desktop, remote, root),
        ResourceKey::ArchOverlay { remote, root, pr } => {
            super::arch::overlay_version(desktop, remote, root, *pr)
        }
        ResourceKey::ArchFiles { remote, root, .. } => {
            super::arch::files_version(desktop, remote, root)
        }
        ResourceKey::ArchPart { remote, root, .. } => {
            super::arch::part_version(desktop, remote, root)
        }
        ResourceKey::RepoFindings { remote } => super::repo_findings::version(desktop, remote),
        ResourceKey::RepoHead { root } => super::repo_head::version(desktop, root),
        ResourceKey::Memory { remote } => sidebar(desktop).memory(remote).0,
        ResourceKey::Worktrees { root } => sidebar(desktop).worktrees(root).0,
        ResourceKey::Inbox => sidebar(desktop).inbox().0,
        ResourceKey::Settings => desktop.service.settings().view().revision,
        ResourceKey::Risk { key } => match desktop.service.settings().view().risk.get(key) {
            Some(view) => view.version,
            None => return Err(risk_not_loaded(key)),
        },
        ResourceKey::Session => {
            super::session::session_version(desktop, Some(&desktop.service.settings().view()))
        }
        ResourceKey::Panels => super::session::panels_version(desktop),
        ResourceKey::View { tab } => super::tabs::view_version(desktop, *tab)?,
        ResourceKey::Diff { tab } => super::diff::version(desktop, *tab)?,
        ResourceKey::Annotations { tab } => {
            let entry = super::diff::listed(desktop, *tab)?;
            super::annotations::annotations_version(desktop, entry.key, &entry.descriptor)
        }
        ResourceKey::BrowserAnnotations { tab } => {
            let entry = super::diff::listed(desktop, *tab)?;
            super::browser_annotations::version(desktop, entry.key, &entry.descriptor)
        }
        ResourceKey::Log { tab } => {
            let entry = super::diff::listed(desktop, *tab)?;
            super::log::log_version(desktop, entry.key, &entry.descriptor)
        }
        ResourceKey::Jobs => super::jobs::version(desktop),
        ResourceKey::Reviewed { tab } => {
            super::reviewed::published_version(desktop, &super::diff::listed(desktop, *tab)?)
        }
        ResourceKey::Pr { tab } => {
            super::pr::published_version(desktop, &super::diff::listed(desktop, *tab)?)
        }
        ResourceKey::PrStatus { remote, number } => {
            let stored = sidebar(desktop).pr_status(remote, *number).0;
            super::pr::status_version(desktop, remote, *number, stored)
        }
    };
    Ok(ResourceVersion(version))
}

/// Applies `command` and answers the versions it moved. A branch change
/// refreshes its project's metadata before the answer, so the `Ack` names
/// that project's `branches` and the frontend refetches them at once. A PR
/// list refresh fetches in the background, and the push brings what it moved.
/// An inbox write publishes before the answer, so the `Ack` names `inbox`;
/// an inbox open also names `tabs` and the tab it left active.
pub fn send(desktop: &DesktopState, command: Command) -> Result<Ack, ErError> {
    let before = sidebar(desktop).versions();
    let git = &*desktop.ports.git;
    let mut opened = None;
    match command {
        Command::ReorderProjects { ordered } => {
            desktop
                .app_owner
                .reorder_projects(&ordered)
                .map_err(|e| failed("", e.to_string()))?;
        }
        Command::DeleteProject { project } => {
            desktop
                .app_owner
                .delete_project_and_its_prs(&project)
                .map_err(|message| failed(&project, message))?;
        }
        Command::AddTrackedBranch { project, name } => {
            desktop
                .app_owner
                .track_branch(git, &project, &name)
                .map_err(|message| failed(&project, message))?;
        }
        Command::RemoveTrackedBranch { project, name } => {
            desktop
                .app_owner
                .untrack_branch(git, &project, &name)
                .map_err(|message| failed(&project, message))?;
        }
        Command::PatchProjectReviewSettings { project, patch } => {
            let patch = er_service::app_records::projects::ProjectReviewSettingsPatch {
                auto_triage_max_diff_kb: patch.auto_triage_max_diff_kb,
                review_ignore_glob_add: patch.review_ignore_glob_add,
                review_ignore_glob_remove: patch
                    .review_ignore_glob_remove
                    .and_then(|index| usize::try_from(index).ok()),
            };
            desktop
                .app_owner
                .patch_project_review_settings(&project, patch)
                .map_err(|e| failed(&project, e.to_string()))?;
        }
        Command::RefreshPrList => refresh_prs(desktop, None)?,
        Command::RefreshProjectPrList { project } => {
            let file = er_service::app_records::projects::load();
            let Some(record) = file.projects.iter().find(|p| p.id == project) else {
                return Err(failed(&project, format!("Project not found: {project}")));
            };
            if let Some(remote) = record.remote.clone() {
                refresh_prs(desktop, Some(remote))?;
            }
        }
        Command::DismissPr { project, number } => {
            desktop.app_owner.dismiss_pr(&project, number);
        }
        Command::UndismissPr { project, number } => {
            desktop
                .app_owner
                .undismiss_pr(&project, number)
                .map_err(|e| failed(&project, e.to_string()))?;
        }
        Command::TrackPr { project, number } => {
            desktop
                .app_owner
                .track_pr(&project, number)
                .map_err(|e| failed(&project, e.to_string()))?;
        }
        Command::UntrackPr { project, number } => {
            desktop
                .app_owner
                .untrack_pr(&project, number)
                .map_err(|e| failed(&project, e.to_string()))?;
        }
        Command::SavePr {
            project,
            number,
            title,
        } => {
            let title = desktop
                .app_owner
                .pr_title_for_project(&project, number, title)
                .map_err(|message| failed(&project, message))?;
            desktop
                .app_owner
                .save_pr(&project, number, &title)
                .map_err(|e| failed(&project, e.to_string()))?;
        }
        Command::UnsavePr { project, number } => {
            desktop
                .app_owner
                .unsave_pr(&project, number)
                .map_err(|e| failed(&project, e.to_string()))?;
        }
        Command::MarkInboxItemRead { id } => {
            let now = er_service::clock::now_epoch_ms();
            write_inbox(desktop, |owner| owner.read_inbox_item(&id, now).map(drop))?;
        }
        Command::MarkAllInboxRead => {
            let now = er_service::clock::now_epoch_ms();
            write_inbox(desktop, |owner| owner.mark_all_inbox_read(now))?;
        }
        Command::MarkInboxItemsRead { ids } => {
            let now = er_service::clock::now_epoch_ms();
            write_inbox(desktop, |owner| owner.mark_inbox_items_read(&ids, now))?;
        }
        Command::ClearReadInboxItems => write_inbox(desktop, AppOwner::clear_read_inbox)?,
        Command::ClearInboxItems { ids } => {
            write_inbox(desktop, |owner| owner.clear_read_inbox_items(&ids))?;
        }
        Command::RefreshNotifications => refresh_prs(desktop, None)?,
        Command::RefreshPrStatus {
            owner,
            repo,
            number,
        } => desktop.app_owner.kick_github_status_refresh(
            Arc::clone(&desktop.ports.github),
            owner,
            repo,
            number,
        ),
        Command::TestNativeNotification => {
            crate::native_notify::show_test_notification(desktop).map_err(|message| ErError {
                kind: ErErrorKind::Refused,
                message,
            })?;
        }
        Command::OpenInboxItem { id, replace } => {
            super::tab_open::service_open_inbox_item(desktop, &id, replace).map_err(refused)?;
            opened = Some(super::tabs::opened(desktop));
        }
        Command::PrefetchInboxItem { id } => {
            super::tab_open::prefetch_inbox_target(&id, desktop).map_err(refused)?;
        }
        Command::EditMemory { remote, edit } => {
            if let Some(missed) = desktop
                .app_owner
                .edit_memory(&remote, edit)
                .map_err(refused)?
            {
                super::notice::tell_error(desktop, missed);
            }
        }
        Command::KnowledgeEdit { remote, edit } => {
            super::knowledge::edit(desktop, &remote, edit)?;
        }
        Command::RefreshKnowledge {
            remote,
            root,
            doc_ids,
        } => super::knowledge::refresh(desktop, &remote, &root, &doc_ids)?,
        Command::ActivityPage { remote, before_id } => {
            super::activity::page(desktop, &remote, &before_id)?;
        }
        Command::ResetJournal { remote } => super::activity::reset(desktop, &remote)?,
        Command::MemoryProposal { remote, action } => {
            super::memory::proposal(desktop, &remote, action)?;
        }
        Command::RunMemoryCondenseFor { remote } => super::memory::condense(desktop, &remote)?,
        Command::ExtractArch { root } => super::arch::extract(desktop, &root)?,
        Command::ImportArch { root, json } => super::arch::import(desktop, &root, &json)?,
        Command::CompareArch { root, other_ref } => {
            super::arch::compare(desktop, &root, &other_ref)?;
        }
        Command::MarkArchException { root, from, to } => {
            super::arch::mark(desktop, &root, &from, &to)?;
        }
        Command::UndoSetupRun { remote, run_id } => {
            super::setup::undo_run(desktop, &remote, &run_id)?;
        }
        Command::SetRepoSetupSettings { remote, settings } => {
            super::setup::set_settings(desktop, &remote, settings)?;
        }
        // Other owners apply these; `send::apply` routes them there.
        other @ (Command::ReloadSettings
        | Command::ApplyConfigPatch { .. }
        | Command::SetReviewFlowModels { .. }
        | Command::RefreshAiModels { .. }
        | Command::UpsertAiProvider { .. }
        | Command::DeleteAiProvider { .. }
        | Command::UpsertAiModel { .. }
        | Command::DeleteAiModel { .. }
        | Command::PreviewUninstall { .. }
        | Command::RunUninstall { .. }
        | Command::LoadRisk { .. }
        | Command::SetAiSelection { .. }
        | Command::SetAiEffort { .. }
        | Command::CheckAppUpdate
        | Command::TogglePanel { .. }
        | Command::NewTab
        | Command::CloseTab { .. }
        | Command::SelectTab { .. }
        | Command::ReorderTabs { .. }
        | Command::OpenPrReview { .. }
        | Command::OpenRemotePr { .. }
        | Command::OpenPrUrl { .. }
        | Command::OpenLocalBranch { .. }
        | Command::OpenProjectBranch { .. }
        | Command::OpenWorktree
        | Command::SetActiveProject { .. }
        | Command::PrefetchPrOpen { .. }
        | Command::PrefetchRemotePrOpen { .. }
        | Command::UpdateTabBrowser { .. }
        | Command::CycleTabBrowserLayout { .. }
        | Command::BrowserNavigate { .. }
        | Command::BrowserBack { .. }
        | Command::BrowserForward { .. }
        | Command::BrowserStop { .. }
        | Command::BrowserReload { .. }
        | Command::SetDiffMode { .. }
        | Command::ChangeBase { .. }
        | Command::SetFilter { .. }
        | Command::RefreshDiff { .. }
        | Command::SelectCommit { .. }
        | Command::ExitHistory { .. }
        | Command::SyncPr { .. }
        | Command::SyncBranch { .. }
        | Command::ToggleReviewed { .. }
        | Command::MarkReviewed { .. }
        | Command::BulkReviewPillar { .. }
        | Command::SetFileCompacted { .. }
        | Command::AddQuestion { .. }
        | Command::AddNote { .. }
        | Command::AddComment { .. }
        | Command::AddDocumentThread { .. }
        | Command::ReplyToThread { .. }
        | Command::UpdateThreadMessage { .. }
        | Command::DeleteThread { .. }
        | Command::ResolveThread { .. }
        | Command::DeleteGithubComment { .. }
        | Command::PromoteToNote { .. }
        | Command::PromoteToComment { .. }
        | Command::PromoteFindingToComment { .. }
        | Command::ReplyToFinding { .. }
        | Command::DismissFinding { .. }
        | Command::DismissFindingAndRemember { .. }
        | Command::SetFindingResolved { .. }
        | Command::ApplyFindingFix { .. }
        | Command::RemoveFindingThread { .. }
        | Command::UpdateFindingResponse { .. }
        | Command::DeleteFindingResponse { .. }
        | Command::ToggleChecklistItem { .. }
        | Command::DeleteReviewArtifact { .. }
        | Command::DeleteDiagram { .. }
        | Command::OpenBrowserDraft { .. }
        | Command::DiscardBrowserDraft { .. }
        | Command::CaptureBrowserDraft { .. }
        | Command::RemoveBrowserDraftImage { .. }
        | Command::SaveBrowserDraft { .. }
        | Command::DeleteBrowserAnnotation { .. }
        | Command::ClearBrowserAnnotations { .. }
        | Command::UpdateBrowserAnnotationAnchors { .. }
        | Command::ArenaStart { .. }
        | Command::ArenaValidateFindings { .. }
        | Command::ArenaAcceptFindings { .. }
        | Command::ArenaDelete { .. }
        | Command::ArenaCancel { .. }
        | Command::ArenaOverride { .. }
        | Command::AskAi { .. }
        | Command::ValidateWithAi { .. }
        | Command::ElaborateWithAi { .. }
        | Command::AskAiOnFinding { .. }
        | Command::RunReview { .. }
        | Command::GenerateTour { .. }
        | Command::RunImportanceAgent { .. }
        | Command::RunMemoryCondense { .. }
        | Command::CheckRepoSetup { .. }
        | Command::StartRepoSetup { .. }
        | Command::ReadGithubFeedback { .. }
        | Command::DismissRepoSetup { .. }
        | Command::AcceptRepoSetup { .. }
        | Command::GenerateDiagram { .. }
        | Command::RunExpertReview { .. }
        | Command::RunScopedReview { .. }
        | Command::RunValidate { .. }
        | Command::FixFindings { .. }
        | Command::RunPrTriage { .. }
        | Command::RunBranchTriage { .. }
        | Command::CancelQueuedTask { .. }
        | Command::CancelRunningTask { .. }
        | Command::RefreshStack { .. }
        | Command::RefreshGithubStatus { .. }
        | Command::ReplyToGithubThread { .. }
        | Command::PullGithubComments { .. }
        | Command::PostGithubPrComment { .. }
        | Command::PostGithubLineComment { .. }
        | Command::SubmitGithubPrDecision { .. }
        | Command::AddPendingReviewComment { .. }
        | Command::RemovePendingReviewComment { .. }
        | Command::SubmitPendingReview { .. }
        | Command::RunGithubPrAction { .. }
        | Command::ReviewFlow { .. }) => {
            return Err(ErError {
                kind: ErErrorKind::Internal,
                message: format!("not a sidebar command: {other:?}"),
            });
        }
    }
    // A publish that moves a version bumps the desktop revision through the
    // host's events, which is how the tick follows the command.
    desktop.app_owner.publish();
    let mut changed: Vec<_> = sidebar(desktop)
        .versions()
        .into_iter()
        .filter(|entry| !before.contains(entry))
        .map(|(key, version)| {
            let version = match &key {
                ResourceKey::ArchMap { remote, root } => {
                    super::arch::map_version(desktop, remote, root)
                }
                _ => version,
            };
            ResourceChanged {
                key,
                version: ResourceVersion(version),
            }
        })
        .collect();
    let created = opened.and_then(|tabs| {
        changed.extend(tabs.changed);
        tabs.created
    });
    Ok(Ack { changed, created })
}

fn refused(message: String) -> ErError {
    ErError {
        kind: ErErrorKind::Refused,
        message,
    }
}

/// One inbox write through the sidebar's owner, which publishes before it
/// saves. The inbox's kind filter is the settings actor's, so this starts
/// the actor, and the publish builds `inbox` for the `Ack` to name.
fn write_inbox(
    desktop: &DesktopState,
    write: impl FnOnce(&AppOwner) -> Result<(), String>,
) -> Result<(), ErError> {
    desktop.service.settings();
    write(&desktop.app_owner).map_err(|message| ErError {
        kind: ErErrorKind::Internal,
        message,
    })
}

/// Starts a PR-list fetch. The inbox prefs come from the settings actor,
/// which owns the config.
fn refresh_prs(desktop: &DesktopState, remote: Option<String>) -> Result<(), ErError> {
    let service = desktop.service.clone();
    let prefs = move || service.settings().view().config.inbox.clone();
    kick_pr_list_refresh(desktop, remote, prefs).map_err(|message| ErError {
        kind: ErErrorKind::Internal,
        message,
    })
}

/// Starts a PR-list fetch through the sidebar's owner, of every project
/// remote or of `remote` alone, and runs the inbox over the result before
/// the fetch ends. A fetch already running absorbs it. `prefs` reads the
/// inbox prefs once the fetch is done.
fn kick_pr_list_refresh(
    desktop: &DesktopState,
    remote: Option<String>,
    prefs: impl FnOnce() -> InboxConfig + Send + 'static,
) -> Result<(), String> {
    let reason = if remote.is_some() {
        "pr_cache_refresh_project_manual"
    } else {
        "pr_cache_refresh_manual"
    };
    let github = Arc::clone(&desktop.ports.github);
    let owner = Arc::clone(&desktop.app_owner);
    let desktop = desktop.clone();
    owner.kick_pr_list_refresh(github, remote, move |failed| {
        let prefs = prefs();
        let (owner, revision) = (&desktop.app_owner, &desktop.desktop_revision);
        let github = &*desktop.ports.github;
        for failure in failed {
            crate::app_owner::startup::sweep_inbox(owner, github, revision, &prefs, Some(failure));
        }
        crate::app_owner::startup::sweep_inbox(owner, github, revision, &prefs, None);
        crate::profile_log::bump_desktop_revision(&desktop.desktop_revision, reason);
    });
    Ok(())
}

fn failed(project: &str, message: String) -> ErError {
    let missing = !project.is_empty()
        && !er_service::app_records::projects::load()
            .projects
            .iter()
            .any(|p| p.id == project);
    ErError {
        kind: if missing {
            ErErrorKind::NotFound
        } else {
            ErErrorKind::Refused
        },
        message,
    }
}

fn sidebar(desktop: &DesktopState) -> &dyn SidebarOwner {
    &*desktop.app_owner
}

/// The settings actor's published view. The first read starts the actor,
/// which loads the config on this thread.
fn settings(desktop: &DesktopState) -> (u64, Resource) {
    let view = desktop.service.settings().view();
    (
        view.revision,
        Resource::Settings(Box::new(er_service::settings_resource(&view))),
    )
}

/// One rules key's risk view, as the settings actor last published it. A
/// key no load named is not there: the load is what resolves a repo to its
/// key, so the frontend sends `load_risk` before it reads.
fn risk(desktop: &DesktopState, key: &str) -> Result<(u64, Resource), ErError> {
    let view = desktop.service.settings().view();
    let version = view.risk.get(key).map(|risk| risk.version);
    match (version, er_service::risk_resource(&view, key)) {
        (Some(version), Some(risk)) => Ok((version, Resource::Risk(risk))),
        _ => Err(risk_not_loaded(key)),
    }
}

fn risk_not_loaded(key: &str) -> ErError {
    ErError {
        kind: ErErrorKind::NotFound,
        message: format!("no risk rules were loaded for {key}"),
    }
}

/// What the relay compares between publishes: each resource with a wire key,
/// and each section of a loaded tab, which that tab's resources are built
/// from.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Watched {
    Tabs,
    Sidebar(ResourceKey),
    Settings,
    Risk(String),
    Session,
    Panels,
    Diff(TabKey),
    Reviewed(TabKey),
    Ai(TabKey),
    Pr(TabKey),
    /// A view the tab records without loading it.
    Mode(TabKey),
    /// A tab's desktop view, under the key the registry issued.
    View(TabKey),
    /// A listed tab's `diff(tab)`: every section its rows read, or its load
    /// failure.
    TabDiff(TabKey),
    /// A loaded tab's `annotations(tab)`: its AI section, reviewed marks
    /// and mode.
    Annotations(TabKey),
    BrowserAnnotations(TabKey),
    Log(TabKey),
    Jobs,
    RepoSetup(String),
    /// A listed tab's `reviewed(tab)`: its marks, the file list they are
    /// counted over and the view, or its load failure.
    TabReviewed(TabKey),
}

impl Watched {
    /// The wire key a change here moves; none while no resource reads it.
    pub fn wire(&self) -> Option<ResourceKey> {
        match self {
            Self::Tabs => Some(ResourceKey::Tabs),
            Self::Sidebar(key) => Some(key.clone()),
            Self::Settings => Some(ResourceKey::Settings),
            Self::Risk(key) => Some(ResourceKey::Risk { key: key.clone() }),
            Self::Session => Some(ResourceKey::Session),
            Self::Panels => Some(ResourceKey::Panels),
            Self::View(key) => Some(ResourceKey::View {
                tab: er_service::wire_tab_key(*key),
            }),
            Self::TabDiff(key) => Some(ResourceKey::Diff {
                tab: er_service::wire_tab_key(*key),
            }),
            Self::Annotations(key) => Some(ResourceKey::Annotations {
                tab: er_service::wire_tab_key(*key),
            }),
            Self::BrowserAnnotations(key) => Some(ResourceKey::BrowserAnnotations {
                tab: er_service::wire_tab_key(*key),
            }),
            Self::Log(key) => Some(ResourceKey::Log {
                tab: er_service::wire_tab_key(*key),
            }),
            Self::Jobs => Some(ResourceKey::Jobs),
            Self::RepoSetup(root) => Some(ResourceKey::RepoSetup { root: root.clone() }),
            Self::TabReviewed(key) => Some(ResourceKey::Reviewed {
                tab: er_service::wire_tab_key(*key),
            }),
            // `pr(tab)`'s version is its PR section's revision.
            Self::Pr(key) => Some(ResourceKey::Pr {
                tab: er_service::wire_tab_key(*key),
            }),
            Self::Diff(_) | Self::Reviewed(_) | Self::Ai(_) | Self::Mode(_) => None,
        }
    }
}

/// Every watched version as its owner last published it. Starts no actor:
/// until something reads `settings`, the settings actor is not watched.
pub fn watched(desktop: &DesktopState) -> BTreeMap<Watched, u64> {
    let tabs = desktop.service.registry().tabs_view();
    let settings = desktop.service.settings_if_started().map(|s| s.view());
    let mut versions = BTreeMap::from([
        (Watched::Tabs, super::tabs::tabs_version(desktop)),
        (
            Watched::Session,
            super::session::session_version(desktop, settings.as_deref()),
        ),
        (Watched::Panels, super::session::panels_version(desktop)),
        (Watched::Jobs, super::jobs::version(desktop)),
    ]);
    versions.extend(super::repo_findings::watched(desktop));
    versions.extend(super::arch::watched(desktop));
    let setups = desktop.service.repo_setups();
    let setup_revision = setups.revision();
    versions.extend(
        setups
            .roots()
            .into_iter()
            .map(|root| (Watched::RepoSetup(root), setup_revision)),
    );
    let sidebar = sidebar(desktop).versions();
    versions.extend(sidebar.into_iter().map(|(key, v)| {
        let v = match &key {
            ResourceKey::PrStatus { remote, number } => {
                super::pr::status_version(desktop, remote, *number, v)
            }
            ResourceKey::ArchMap { remote, root } => {
                super::arch::map_version(desktop, remote, root)
            }
            _ => v,
        };
        (Watched::Sidebar(key), v)
    }));
    // A status whose fetches stored nothing has no stored version, and stays
    // watched after the fetch ends so its `fetching: false` is pushed.
    for key in super::pr::fetched_keys(desktop) {
        let ResourceKey::PrStatus { remote, number } = &key else {
            continue;
        };
        let fetching = super::pr::status_version(desktop, remote, *number, 0);
        versions.entry(Watched::Sidebar(key)).or_insert(fetching);
    }
    if let Ok(view) = desktop.view.lock() {
        versions.extend(
            view.browser_revisions()
                .map(|(key, tick)| (Watched::View(key), tick)),
        );
    }
    if let Some(view) = settings {
        versions.insert(Watched::Settings, view.revision);
        versions.extend(
            view.risk
                .iter()
                .map(|(key, risk)| (Watched::Risk(key.clone()), risk.version)),
        );
    }
    // Only a tab that loaded or failed has a diff to announce; a tab still
    // at version 0 announces nothing until it does.
    versions.extend(tabs.tabs.iter().filter_map(|entry| {
        let version = super::diff::published_version(desktop, entry.key, &entry.descriptor);
        (version > 0).then_some((Watched::TabDiff(entry.key), version))
    }));
    versions.extend(
        tabs.tabs
            .iter()
            .filter_map(|entry| {
                let content = desktop.service.tab_content(entry.key, &entry.descriptor)?;
                let annotations = super::annotations::content_version(desktop, &content);
                Some([
                    (
                        Watched::BrowserAnnotations(entry.key),
                        er_service::browser_annotations_version(&content),
                    ),
                    (Watched::Annotations(entry.key), annotations),
                    (Watched::Log(entry.key), er_service::log_version(&content)),
                ])
            })
            .flatten(),
    );
    versions.extend(tabs.tabs.iter().filter_map(|entry| {
        let version = super::reviewed::published_version(desktop, entry);
        (version > 0).then_some((Watched::TabReviewed(entry.key), version))
    }));
    for view in desktop.service.published_views() {
        for (&key, content) in &view.tabs {
            versions.extend([
                (Watched::Diff(key), content.diff.revision),
                (Watched::Reviewed(key), content.reviewed.revision),
                (Watched::Ai(key), content.ai.revision),
                (Watched::Pr(key), content.pr.revision),
                (Watched::Mode(key), content.mode_revision),
            ]);
        }
    }
    versions
}
