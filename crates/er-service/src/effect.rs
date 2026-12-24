//! Off-actor effects: the code that may block.
//!
//! This module runs on an effect thread, never on the actor loop, so its
//! `deps.ports()` call passes the guard. It resolves open targets and loads
//! each tab's content; the actor applies what a load returns.

use std::borrow::Borrow;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use er_core::diff::{CompactionConfig, DiffFile, DiffFileHeader};
use er_core::diff_load;
use er_core::preview_key::StampSource;
use er_core::tab_identity::{own_diff, DiffMode, ResolvedTab, ReviewBucket};
use er_core::tab_refresh::compute_stale_files;
use er_core::tabs_record::TabDescriptor;
use er_git::diff_load::parse_lazy_file;
use er_git::preview_stamps::capture_stamps;
use er_github::diff_load::{fetch_pr_refresh_with, fetch_raw_with_preview_head, PrRefreshInputs};
use er_store::kinds::session;

use crate::ai_extras::read_extras;
use crate::annotations::failed;
use crate::content::preview_inputs;
use crate::content::{
    read_stamped, AiSection, DiffMeta, DiffSection, LoadedDiff, LoadedTab, PrSection, ReloadedAi,
    ScopeStats, SidecarStamp, TabContent,
};
use crate::deps::WorkspaceDeps;
use crate::diff_reuse::{self, DiffFetch, KeptDiff};
use crate::error::WorkspaceError;
use crate::file_texts::TextSource;
use crate::history::HistoryInput;
use crate::protocol::{OpenTarget, TabContext, WorkspaceTarget};
use crate::tab_ai::{assemble_tab_ai, TabAiLoad};
use crate::tab_identity::{
    cross_tour_bucket_er_dir, managed_root, pr_bucket_er_dir, resolve_descriptor,
    tour_bucket_er_dir, unresolved_root,
};
use crate::tab_pr::{load_pr, PrLoad};
use crate::tab_refresh::{self, AnchorOwner};
use er_core::freshness::RemoteTips;

pub(crate) fn resolve_target(
    deps: &WorkspaceDeps,
    target: &OpenTarget,
) -> Result<WorkspaceTarget, WorkspaceError> {
    let parts = pr_parts(target)?;
    let remote = if parts.owner.is_empty() || parts.repo.is_empty() {
        String::new()
    } else {
        format!("{}/{}", parts.owner, parts.repo)
    };
    let listed = deps
        .app_registry()
        .and_then(|registry| registry.recent_prs().listed(&remote, parts.number))
        .and_then(|listed| listed.state);
    let pr_state = if remote.is_empty() {
        None
    } else if listed.is_some() {
        listed
    } else {
        Some(
            deps.ports()
                .github
                .pr_state(&parts.owner, &parts.repo, parts.number)
                .map_err(|error| WorkspaceError::Failed(error.to_string()))?,
        )
    };
    Ok(WorkspaceTarget {
        repo_root: target.repo_root().to_string(),
        remote,
        pr_number: Some(parts.number),
        branch: None,
        label: label(&parts),
        pr_state,
    })
}

struct PrParts {
    owner: String,
    repo: String,
    number: u64,
}

fn pr_parts(target: &OpenTarget) -> Result<PrParts, WorkspaceError> {
    match target {
        OpenTarget::PrUrl { url, .. } => {
            let pr = er_github::parse_github_pr_url(url)
                .ok_or_else(|| WorkspaceError::Failed(format!("not a GitHub PR URL: {url}")))?;
            Ok(PrParts {
                owner: pr.owner,
                repo: pr.repo,
                number: pr.number,
            })
        }
        OpenTarget::RemotePr {
            owner,
            repo,
            number,
            ..
        } => Ok(PrParts {
            owner: owner.clone(),
            repo: repo.clone(),
            number: *number,
        }),
        OpenTarget::PrReview {
            remote, pr_number, ..
        } => {
            let (owner, repo) = remote.split_once('/').unwrap_or_default();
            Ok(PrParts {
                owner: owner.to_string(),
                repo: repo.to_string(),
                number: *pr_number,
            })
        }
    }
}

fn label(parts: &PrParts) -> String {
    if parts.owner.is_empty() || parts.repo.is_empty() {
        format!("pr-{}", parts.number)
    } else {
        format!("{}/{}#{}", parts.owner, parts.repo, parts.number)
    }
}

/// The bucket `tab`'s private sidecars live in, in the mode it shows: its
/// managed root, else the unresolved root of its repo. A load stores it as
/// `TabContext::er_dir`.
pub fn tab_bucket(git: &dyn er_git::Git, tab: &ResolvedTab) -> String {
    managed_root(&tab.identity(), git)
        .unwrap_or_else(|| unresolved_root(&tab.repo_root, git))
        .er_dir()
}

/// The bucket a saved tab's first load would use, with no load: its
/// descriptor resolved as a restore does, in the mode it opens on.
pub fn descriptor_bucket(
    git: &dyn er_git::Git,
    tab: &TabDescriptor,
) -> Result<String, WorkspaceError> {
    let resolved =
        resolve_descriptor(git, tab).map_err(|error| failed("resolve the tab", error))?;
    Ok(tab_bucket(git, &resolved))
}

/// The input of a tab's first load: its descriptor resolved as a restore
/// does, shown in `mode` when one is given.
pub(crate) fn first_load(
    deps: &WorkspaceDeps,
    tab: &TabDescriptor,
    mode: Option<DiffMode>,
) -> Result<LoadInput, WorkspaceError> {
    let mut resolved = resolve_descriptor(&*deps.ports().git, tab)
        .map_err(|error| failed("resolve the tab", error))?;
    // A tab opened straight into History returns to the view it opens on.
    let history = HistoryInput {
        prev: None,
        return_mode: er_git::history::return_mode(
            resolved.mode,
            resolved.tour_is_pr,
            resolved.identity().is_remote(),
        ),
        select: None,
    };
    if let Some(mode) = mode {
        resolved.mode = mode;
    }
    Ok(LoadInput {
        tab: resolved,
        auto_unmark: true,
        recheck_branch: false,
        fetch_pr_refs: false,
        pr_refs_fetched: false,
        prev_ai: None,
        prev_branch_diff_hash: String::new(),
        expanded: BTreeSet::new(),
        context: HashMap::new(),
        prev_pr: None,
        refresh_pr: false,
        adopt_head_oid: None,
        tips: RemoteTips::default(),
        history,
        prev_meta: None,
        committed_unpushed: false,
        kept: None,
        warmed: None,
        background: false,
    })
}

pub(crate) struct LoadInput {
    pub tab: ResolvedTab,
    /// Clear reviewed marks whose file moved. A mode switch keeps them: the
    /// views show different diffs, so a different hash is not a change.
    pub auto_unmark: bool,
    /// Re-read the checkout's branch first, as a refresh of a plain tab does.
    pub recheck_branch: bool,
    /// Fetch the refs the diff compares first, as a sync or a first entry into
    /// the PR diff does: a local PR's head and base, or a branch view's
    /// `origin/<base>`.
    pub fetch_pr_refs: bool,
    pub pr_refs_fetched: bool,
    /// The AI state the tab held, `None` for a tab not loaded yet. A plain
    /// tab's non-branch view fetches the branch diff only when it held data,
    /// and a reload keeps its staleness.
    pub prev_ai: Option<Arc<AiSection>>,
    pub prev_branch_diff_hash: String,
    pub expanded: BTreeSet<String>,
    pub context: HashMap<String, usize>,
    pub prev_pr: Option<Arc<PrSection>>,
    pub refresh_pr: bool,
    pub adopt_head_oid: Option<String>,
    /// What the desktop's probes last posted, measured again against the
    /// loaded diff.
    pub tips: RemoteTips,
    pub history: HistoryInput,
    /// The diff the tab held. History, Conflicts and Hidden keep its hashes
    /// and PR head.
    pub prev_meta: Option<Arc<DiffMeta>>,
    /// Whether Staged still shows the last commit; the load clears it by the
    /// rules on `committed_unpushed` in the content.
    pub committed_unpushed: bool,
    pub kept: Option<KeptDiff>,
    pub warmed: Option<(String, Option<String>)>,
    pub background: bool,
}

pub(crate) fn reload_input(content: &TabContent, mode: DiffMode) -> LoadInput {
    let mut tab = content.tab.clone();
    tab.mode = mode;
    LoadInput {
        tab,
        auto_unmark: true,
        recheck_branch: true,
        fetch_pr_refs: false,
        pr_refs_fetched: content.pr_refs_fetched,
        prev_ai: Some(Arc::clone(&content.ai)),
        prev_branch_diff_hash: content.diff.meta.branch_diff_hash.clone(),
        expanded: content.diff.expanded.clone(),
        context: content.diff.context.clone(),
        prev_pr: Some(Arc::clone(&content.pr)),
        refresh_pr: false,
        adopt_head_oid: None,
        tips: content.freshness.value.tips.clone(),
        history: HistoryInput::carried(content.history.clone()),
        prev_meta: Some(Arc::clone(&content.diff.meta)),
        committed_unpushed: content.diff.meta.committed_unpushed,
        kept: None,
        warmed: None,
        background: false,
    }
}

fn shows_last_commit(git: &dyn er_git::Git, tab: &ResolvedTab) -> bool {
    let staged = git.diff_raw("staged", &tab.base_branch, &tab.repo_root, None);
    staged.is_ok_and(|raw| raw.is_empty())
        && git.diff_raw_range("HEAD~1", "HEAD", &tab.repo_root).is_ok()
}

/// Fetches a branch view's `origin/<base>` again, so a sync compares against
/// current origin. Best effort: offline, the diff is still
/// recomputed against the base already fetched. A base pinned under
/// `refs/er/` is a deleted branch's last commit, with nothing on origin.
fn fetch_branch_base(git: &dyn er_git::Git, tab: &mut ResolvedTab) {
    let base = tab.base_branch.clone();
    let base_short = base.strip_prefix("origin/").unwrap_or(&base);
    if er_github::is_pinned_pr_base(base_short) {
        return;
    }
    if let Ok(resolved) = er_github::fetch_base_branch_ref(git, &tab.repo_root, base_short) {
        tab.base_branch = resolved;
    }
}

/// `base` as a ref the diff can use: a read-only branch
/// view takes a ref already present, `origin/<base>` first; every other tab
/// takes the local branch, `origin/<base>`, or fetches it from origin.
pub(crate) fn resolve_base(
    deps: &WorkspaceDeps,
    tab: &ResolvedTab,
    base: &str,
) -> Result<String, WorkspaceError> {
    let base = base.trim();
    if base.is_empty() {
        return Err(WorkspaceError::Failed("Base branch cannot be empty".into()));
    }
    if tab.identity().is_remote() {
        return Err(WorkspaceError::Failed(
            "Cannot change the compare base of a remote-only PR — the diff comes from GitHub's PR API"
                .into(),
        ));
    }
    let git = &*deps.ports().git;
    if tab.local_branch_view.is_some() && tab.checkout_root.is_none() {
        let short = base.strip_prefix("origin/").unwrap_or(base);
        return [format!("origin/{short}"), short.to_string()]
            .into_iter()
            .find(|candidate| er_github::ref_exists_locally(git, &tab.repo_root, candidate))
            .ok_or_else(|| {
                WorkspaceError::Failed(format!(
                    "No local ref for '{base}' — fetch the branch first"
                ))
            });
    }
    er_github::ensure_base_ref_available(git, &tab.repo_root, base)
        .map_err(|error| failed("resolve the base", error))
}

/// Loads one tab's content in its mode, by the steps a full diff refresh
/// runs on a `TabState`: fetch and parse the diff, hash it, load and assemble
/// the AI sidecars, follow moved comments, mark stale findings, and clear the
/// reviewed marks that no longer hold.
pub(crate) fn load_tab(
    deps: &WorkspaceDeps,
    mut input: LoadInput,
) -> Result<LoadedTab, WorkspaceError> {
    let ports = if input.background {
        deps.ports().background()
    } else {
        deps.ports().clone()
    };
    let git = &*ports.git;
    let mut tab = input.tab;
    if input.recheck_branch && tab.remote_repo.is_none() && tab.local_branch_view.is_none() {
        tab.current_branch = git
            .current_branch(&tab.repo_root)
            .map_err(|error| failed("read the checkout's branch", error))?;
    }
    // Resolved on every load by the desktop watcher's rule, so a branch
    // checked out, or moved to another worktree, since the last load is read
    // from where it is now.
    let watched = er_git::checkout::watched_branch(
        tab.identity().is_remote(),
        tab.local_branch_view.as_deref(),
        &tab.current_branch,
    );
    tab.checkout_root = watched
        .and_then(|branch| er_git::checkout::resolve_head_checkout(git, &tab.repo_root, &branch));
    let mut pr_refs_fetched = input.pr_refs_fetched;
    let (mut fetched_commits, mut fetched_head) = (None, None);
    if input.fetch_pr_refs && !tab.identity().is_remote() {
        if let Some(pr_number) = tab.pr_number {
            let fetched = fetch_pr_refresh_with(
                &*ports.github,
                git,
                &PrRefreshInputs {
                    repo_root: tab.repo_root.clone(),
                    pr_number,
                },
            )
            .map_err(|error| failed("fetch the PR refs", error))?;
            tab.pr_head_ref = Some(fetched.head_ref);
            tab.base_branch = fetched.resolved_base;
            pr_refs_fetched = true;
            fetched_commits = Some(fetched.commits);
            fetched_head = fetched.last_diff_head_oid;
        } else if tab.mode == DiffMode::Branch {
            fetch_branch_base(git, &mut tab);
        }
    }
    // History, Conflicts and Hidden diff no scope: each loads its own files,
    // and History's list reads the PR section, so that loads first.
    let mut own = None;
    let mut conflicts = None;
    if own_diff(tab.mode) {
        let preview = input
            .prev_meta
            .as_ref()
            .and_then(|meta| meta.preview_head_oid.clone());
        let pr = load_pr(
            deps,
            &tab,
            PrLoad {
                prev: input.prev_pr.as_deref(),
                force: input.refresh_pr,
                fetched_commits: fetched_commits.take(),
                fetched_head: fetched_head.take(),
                preview_head_oid: preview.as_deref(),
                adopt_head_oid: input.adopt_head_oid.take(),
            },
        );
        let mut view = crate::history::load(git, &tab, &input.history, &pr.commits);
        conflicts = view.conflicts;
        if let Some(head) = view.fetched_head.take() {
            tab.pr_head_ref = Some(head);
            pr_refs_fetched = true;
        }
        own = Some((view, pr, preview));
    }
    if tab.mode == DiffMode::PrDiff && tab.pr_number.is_none() {
        return Err(WorkspaceError::Failed(
            "No PR number set for this tab".into(),
        ));
    }

    let id = tab.identity();
    let er_dir = tab_bucket(git, &tab);
    let comments_dir = pr_bucket_er_dir(&id, git).unwrap_or_else(|| er_dir.clone());
    let remote_only = id
        .is_remote()
        .then_some(tab.remote_repo.as_deref())
        .flatten();
    let rules_key = er_git::slug::rules_key(git, &tab.repo_root, remote_only);
    let risk_artifact = er_store::kinds::risk_rules::load_risk_rules_table(&rules_key);
    let store = er_store::layout::store();
    let scope = crate::annotations::bucket_scope(&er_dir)?;
    let mut marks = session::load_reviewed(&store, &scope).unwrap_or_default();
    let (prev_tour_stale, prev_stale_files) = input
        .prev_ai
        .as_ref()
        .map(|ai| (ai.state.tour_stale, ai.state.stale_files.clone()))
        .unwrap_or_default();
    let held_ai = input
        .prev_ai
        .as_ref()
        .is_some_and(|ai| ai.state.has_data() || ai.state.has_questions() || ai.state.has_tour());
    let reload = |stamp: &SidecarStamp, diff_hash: &str, branch_diff_hash: &str| {
        let mut state = er_store::kinds::loader::load_ai_state_with_arbiter(
            &er_dir,
            crate::tab_ai::review_diff_hash(&id, diff_hash, branch_diff_hash),
            id.storage_branch_scope(),
            stamp.arbiter.as_deref(),
        );
        let load = TabAiLoad {
            identity: id,
            git,
            er_dir: &er_dir,
            diff_hash,
            branch_diff_hash,
        };
        assemble_tab_ai(&mut state, &load, prev_tour_stale, prev_stale_files.clone());
        state
    };

    let committed_unpushed = input.committed_unpushed
        && tab.mode == DiffMode::Staged
        && tab.local_branch_view.is_none()
        && shows_last_commit(git, &tab);
    let fetch = |scope: &str| {
        fetch_raw_with_preview_head(&*ports.git, &*ports.github, &id, scope, committed_unpushed)
            .map_err(|error| failed("fetch the diff", error))
    };
    let branch_view = tab.local_branch_view.is_some();
    let expanded = input.expanded;
    let oids = diff_reuse::oids(git, &tab);
    let warmed = input.warmed.take().filter(|_| own.is_none());
    let kept = input
        .kept
        .take()
        .filter(|kept| {
            own.is_none() && kept.fetch == DiffFetch::of(&tab) && kept.diff.meta.oids == oids
        })
        .map(|kept| kept.diff);
    let own_hash = own.as_ref().map(|_| {
        input
            .prev_meta
            .as_ref()
            .map(|meta| meta.diff_hash.clone())
            .unwrap_or_default()
    });
    let settling = Settle {
        deps,
        tab: &tab,
        committed_unpushed,
        own_hash,
    };
    let (body, history, own_pr) = match (own, kept) {
        (Some((view, pr, preview)), _) => {
            let raw = RawDiff {
                raw: view.raw,
                preview_head_oid: preview,
                parsed: view.parsed,
            };
            let fresh = settling.fresh(raw, input.context);
            (Shown::Fresh(Box::new(fresh)), view.history, Some(pr))
        }
        (None, Some(diff)) => (Shown::Kept(diff), input.history.prev.clone(), None),
        (None, None) => {
            let (raw, preview_head_oid) = match warmed {
                Some(warmed) => warmed,
                None => fetch(diff_reuse::diff_scope(&tab))?,
            };
            let mut parsed = diff_load::parse_raw(&raw, &CompactionConfig::default(), |path| {
                expanded.contains(path)
            });
            if !parsed.lazy {
                for file in &mut parsed.files {
                    if file.compacted && expanded.contains(&file.path) {
                        expand_file(deps, &tab, &raw, &parsed.headers, file)
                            .map_err(|error| failed("expand a file", error))?;
                    }
                }
            }
            let raw = RawDiff {
                raw,
                preview_head_oid,
                parsed,
            };
            let fresh = settling.fresh(raw, input.context);
            (
                Shown::Fresh(Box::new(fresh)),
                input.history.prev.clone(),
                None,
            )
        }
    };
    let own_view = own_pr.is_some();
    let raw = body.raw();
    let diff_hash = body.diff_hash().to_string();
    let raw_is_branch_diff = diff_reuse::raw_is_branch_diff(&tab);
    let kept_body = matches!(body, Shown::Kept(_));
    let fetched_branch =
        if !kept_body && !own_view && !branch_view && !raw_is_branch_diff && held_ai {
            Some(
                git.diff_raw(
                    "branch",
                    &tab.base_branch,
                    &tab.repo_root,
                    tab.pr_head_ref.as_deref(),
                )
                .map_err(|error| failed("fetch the branch diff", error))?,
            )
        } else {
            None
        };
    let branch_raw = if branch_view || own_view {
        None
    } else if raw_is_branch_diff {
        Some(raw)
    } else {
        fetched_branch.as_deref()
    };
    let branch_diff_hash = match (&body, branch_view, branch_raw) {
        (Shown::Kept(diff), _, _) => diff.meta.branch_diff_hash.clone(),
        (_, true, _) => diff_hash.clone(),
        (_, false, Some(branch)) if fetched_branch.is_some() => {
            er_core::hash::compute_diff_hash(branch)
        }
        (_, false, Some(_)) => diff_hash.clone(),
        (_, false, None) => input.prev_branch_diff_hash,
    };
    let dirs = stamped_dirs(&er_dir, &comments_dir, &id, git);
    let (ai_stamp, (mut state, ai_extras)) = read_stamped(dirs, |stamp| {
        let state = reload(stamp, &diff_hash, &branch_diff_hash);
        (state, read_extras(&tab, git, &er_dir, &comments_dir))
    });
    let hashed_raw = if branch_view { Some(raw) } else { branch_raw };
    let current_hashes = match &body {
        Shown::Kept(_) => input
            .prev_ai
            .as_ref()
            .and_then(|ai| ai.reattachment.file_hashes.clone()),
        Shown::Fresh(_) => hashed_raw.map(er_core::hash::compute_per_file_hashes),
    };
    // ADR 0004
    let reviewed_raw = match id.review_bucket() {
        ReviewBucket::Staged | ReviewBucket::Unstaged => Some(raw),
        _ => branch_raw,
    };
    if state.is_stale {
        if let Some(reviewed_raw) = reviewed_raw {
            compute_stale_files(&mut state, reviewed_raw);
        }
    }

    let (cleared, marks_seq) = if input.auto_unmark && !own_view {
        clear_moved_marks(
            &mut marks,
            raw,
            body.files(),
            id.persists_reviewed(),
            &store,
            &scope,
        )
    } else {
        (0, None)
    };
    let file_hashes = diff_load::reviewed_file_hashes(raw, &marks);

    let preview_head_oid = body.preview_head_oid().map(str::to_string);
    let pr = match own_pr {
        Some(pr) => pr,
        None => load_pr(
            deps,
            &tab,
            PrLoad {
                prev: input.prev_pr.as_deref(),
                force: input.refresh_pr,
                fetched_commits,
                fetched_head,
                preview_head_oid: preview_head_oid.as_deref(),
                adopt_head_oid: input.adopt_head_oid,
            },
        ),
    };
    let unstaged = match &body {
        Shown::Kept(diff) => diff.meta.scope_stats.unstaged.0,
        Shown::Fresh(fresh) => fresh.scope_stats.unstaged.0,
    };
    let freshness = crate::freshness::measure(git, &tab, input.tips, unstaged);
    let ui = crate::ui_annotations::read(deps, &er_dir);
    let browser = crate::browser_annotations::read(deps, &er_dir);
    let diff = match body {
        Shown::Kept(diff) => LoadedDiff::Kept(diff),
        Shown::Fresh(fresh) => {
            let commits = crate::history::scroller(git, &tab, history.as_deref(), &pr.commits);
            let (merge_active, unresolved) = conflicts.unwrap_or_else(|| {
                (
                    !id.is_remote() && git.is_merge_in_progress(&tab.repo_root),
                    0,
                )
            });
            let FreshDiff {
                raw,
                headers,
                lazy,
                files,
                context_lines,
                stamps,
                scope_stats,
                diff_hash,
                ..
            } = *fresh;
            let meta = DiffMeta {
                headers,
                raw,
                lazy,
                diff_hash,
                branch_diff_hash,
                preview_head_oid,
                stamps,
                scope_stats,
                rules_key,
                risk_artifact,
                commits,
                committed_unpushed,
                merge_active,
                unresolved,
                oids,
            };
            LoadedDiff::Fresh {
                files,
                meta: Arc::new(meta),
                expanded,
                context: context_lines,
            }
        }
    };
    let kept_texts = input
        .prev_ai
        .as_ref()
        .map(|ai| ai.reattachment.texts.clone())
        .unwrap_or_default();
    let meta = diff.meta();
    let reattachment = tab_refresh::Attach {
        files: diff.files(),
        lazy: meta.lazy,
        current_hash: &meta.diff_hash,
        file_hashes: current_hashes,
        owner: AnchorOwner::of(&tab, &er_dir, &comments_dir),
        texts: TextSource {
            inputs: preview_inputs(&tab, meta, history.as_deref()),
            tab: &tab,
            kept: &kept_texts,
            ports: Some(&ports),
        },
    }
    .writing_back(&mut state, &er_dir, &comments_dir);
    let context = TabContext {
        er_dir,
        comments_dir,
        is_remote: id.is_remote(),
        repo_root: tab.repo_root.clone(),
        base_branch: tab.base_branch.clone(),
        scope: match tab.mode {
            DiffMode::Unstaged => "unstaged",
            DiffMode::Staged => "staged",
            _ => "branch",
        }
        .to_string(),
        remote_repo: tab.remote_repo.clone(),
        pr_number: tab.pr_number,
        pr_head_ref: tab.pr_head_ref.clone(),
        local_branch_view: tab.local_branch_view.clone(),
        checkout_root: tab.checkout_root.clone(),
        branch_diff_hash: meta.branch_diff_hash.clone(),
        diff_hash: meta.diff_hash.clone(),
        head_oid: meta.oids.head.clone().or_else(|| pr.head_oid.clone()),
    };
    Ok(LoadedTab {
        tab,
        context,
        pr_refs_fetched,
        diff,
        marks,
        file_hashes,
        ai: state,
        reattachment,
        ai_stamp,
        ai_extras,
        pr,
        freshness,
        history,
        cleared,
        marks_seq,
        ui,
        browser,
    })
}

struct RawDiff {
    raw: String,
    preview_head_oid: Option<String>,
    parsed: diff_load::ParsedDiff,
}

struct Settle<'a> {
    deps: &'a WorkspaceDeps,
    tab: &'a ResolvedTab,
    committed_unpushed: bool,
    own_hash: Option<String>,
}

impl Settle<'_> {
    fn fresh(&self, raw: RawDiff, context: HashMap<String, usize>) -> FreshDiff {
        let RawDiff {
            raw,
            preview_head_oid,
            mut parsed,
        } = raw;
        let tab = self.tab;
        let git = &*self.deps.ports().git;
        let is_remote = tab.identity().is_remote();
        let context_lines = with_context(self.deps, tab, &mut parsed.files, context);
        let stamps = capture_stamps(
            git,
            &parsed.files,
            &StampSource {
                repo_root: &tab.repo_root,
                checkout_root: tab.checkout_root.as_deref(),
                is_remote,
                mode: tab.mode,
                committed_unpushed: self.committed_unpushed,
                revision: tab
                    .local_branch_view
                    .as_deref()
                    .or(tab.pr_head_ref.as_deref()),
            },
        );
        let live_checkout = tab.local_branch_view.is_none() || tab.checkout_root.is_some();
        let scope_stats = if !is_remote && live_checkout {
            ScopeStats {
                unstaged: git.diff_shortstat(&tab.repo_root, false),
                staged: git.diff_shortstat(&tab.repo_root, true),
            }
        } else {
            ScopeStats::default()
        };
        let diff_hash = self
            .own_hash
            .clone()
            .unwrap_or_else(|| er_core::hash::compute_diff_hash(&raw));
        FreshDiff {
            raw,
            preview_head_oid,
            headers: parsed.headers,
            lazy: parsed.lazy,
            files: parsed.files.into_iter().map(Arc::new).collect(),
            context_lines,
            stamps,
            scope_stats,
            diff_hash,
        }
    }
}

struct FreshDiff {
    raw: String,
    preview_head_oid: Option<String>,
    headers: Vec<DiffFileHeader>,
    lazy: bool,
    files: Vec<Arc<DiffFile>>,
    context_lines: HashMap<String, usize>,
    stamps: er_core::preview_key::PreviewStamps,
    scope_stats: ScopeStats,
    diff_hash: String,
}

enum Shown {
    Fresh(Box<FreshDiff>),
    Kept(Arc<DiffSection>),
}

impl Shown {
    fn raw(&self) -> &str {
        match self {
            Self::Fresh(fresh) => &fresh.raw,
            Self::Kept(diff) => &diff.meta.raw,
        }
    }

    fn diff_hash(&self) -> &str {
        match self {
            Self::Fresh(fresh) => &fresh.diff_hash,
            Self::Kept(diff) => &diff.meta.diff_hash,
        }
    }

    fn preview_head_oid(&self) -> Option<&str> {
        match self {
            Self::Fresh(fresh) => fresh.preview_head_oid.as_deref(),
            Self::Kept(diff) => diff.meta.preview_head_oid.as_deref(),
        }
    }

    fn files(&self) -> &[Arc<DiffFile>] {
        match self {
            Self::Fresh(fresh) => &fresh.files,
            Self::Kept(diff) => &diff.files,
        }
    }
}

/// The AI state of `content` read again from its sidecars: per-file staleness
/// is kept, since only a diff refresh recomputes it. `None` when the sidecars
/// have not moved since the content read them, unless `always`.
pub(crate) fn reload_ai(
    deps: &WorkspaceDeps,
    content: &TabContent,
    always: bool,
) -> Option<ReloadedAi> {
    let er_dir = content.context.er_dir.as_str();
    let dirs = content.ai.stamp.dirs.clone();
    let (stamp, state) = read_stamped(dirs, |stamp| {
        if !always && !content.ai.stamp.moved_to(stamp) {
            return None;
        }
        let id = content.tab.identity();
        let mut state = er_store::kinds::loader::load_ai_state_with_arbiter(
            er_dir,
            content.review_diff_hash(),
            id.storage_branch_scope(),
            stamp.arbiter.as_deref(),
        );
        let load = TabAiLoad {
            identity: id,
            git: &*deps.ports().git,
            er_dir,
            diff_hash: &content.context.diff_hash,
            branch_diff_hash: &content.context.branch_diff_hash,
        };
        let prev = &content.ai.state;
        assemble_tab_ai(&mut state, &load, prev.tour_stale, prev.stale_files.clone());
        let reattachment = content
            .attach_over(&content.diff.files, Some(deps.ports()))
            .in_memory(&mut state);
        let comments_dir = &content.context.comments_dir;
        let extras = read_extras(&content.tab, load.git, er_dir, comments_dir);
        Some((state, reattachment, extras))
    });
    let (state, reattachment, extras) = state?;
    Some(ReloadedAi {
        state,
        reattachment,
        stamp,
        extras,
        diff_revision: content.diff.revision,
    })
}

/// The buckets a tab's AI state reads, the view's own first: the
/// GitHub-comment bucket, then both tour buckets, each once.
fn stamped_dirs(
    er_dir: &str,
    comments_dir: &str,
    id: &er_core::tab_identity::TabIdentity<'_>,
    git: &dyn er_git::Git,
) -> Vec<String> {
    let tours = [
        tour_bucket_er_dir(id, git),
        cross_tour_bucket_er_dir(id, git),
    ];
    let mut dirs = vec![er_dir.to_string()];
    for dir in [Some(comments_dir.to_string())]
        .into_iter()
        .chain(tours)
        .flatten()
    {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// Drops the marks whose file left the diff or changed since it was marked.
/// A tab that persists its marks drops them from the saved marks, read and
/// saved under the scope lock, so a toggle saved since the load read `marks`
/// stays; `marks` becomes what was saved. Only a mark still as the load read
/// it is judged: one toggled since was hashed against a newer diff than
/// `raw`. When `marks` itself clears nothing, nothing is locked or saved.
/// Answers how many were dropped, and the sequence a save took under the lock.
pub(crate) fn clear_moved_marks(
    marks: &mut HashMap<String, String>,
    raw: &str,
    files: &[impl Borrow<DiffFile>],
    persists: bool,
    store: &er_store::ArtifactStore,
    scope: &er_store::Scope,
) -> (usize, Option<u64>) {
    let read = marks.clone();
    let clear = |marks: &mut HashMap<String, String>| {
        let mut judged: HashMap<String, String> = marks
            .iter()
            .filter(|(path, hash)| read.get(*path) == Some(*hash))
            .map(|(path, hash)| (path.clone(), hash.clone()))
            .collect();
        let mut gone = if files.is_empty() {
            Vec::new()
        } else {
            diff_load::orphaned_reviewed(&judged, files)
        };
        for path in &gone {
            judged.remove(path);
        }
        let hashes = diff_load::reviewed_file_hashes(raw, &judged);
        gone.extend(diff_load::changed_reviewed(&judged, &hashes));
        for path in &gone {
            marks.remove(path);
        }
        gone.len()
    };
    if clear(&mut read.clone()) == 0 {
        return (0, None);
    }
    if persists {
        if let Ok(saved) = crate::annotations::update_marks(store, scope, clear) {
            *marks = saved.map;
            return (saved.changed, (saved.changed > 0).then_some(saved.seq));
        }
    }
    (clear(marks), None)
}

/// Fetches each listed file again with its count, as `+` asks;
/// answers the counts whose file the diff still holds and fetched.
fn with_context(
    deps: &WorkspaceDeps,
    tab: &ResolvedTab,
    files: &mut [DiffFile],
    context: HashMap<String, usize>,
) -> HashMap<String, usize> {
    if context.is_empty() || !takes_context(tab) {
        return HashMap::new();
    }
    let git = &*deps.ports().git;
    context
        .into_iter()
        .filter(|(path, lines)| {
            let Some(file) = files.iter_mut().find(|f| &f.path == path && !f.compacted) else {
                return false;
            };
            fetch_context(git, tab, file, *lines).is_ok()
        })
        .collect()
}

/// Whether the tab's files can be fetched again with another count: a remote
/// PR has no clone, and History's files are one commit's.
fn takes_context(tab: &ResolvedTab) -> bool {
    !tab.identity().is_remote() && tab.mode != DiffMode::History
}

fn fetch_context(
    git: &dyn er_git::Git,
    tab: &ResolvedTab,
    file: &mut DiffFile,
    lines: usize,
) -> anyhow::Result<()> {
    er_git::refetch_file_with_context(
        file,
        git,
        &tab.repo_root,
        tab.mode.git_mode(),
        &tab.base_branch,
        lines,
        tab.pr_head_ref.as_deref(),
    )
}

pub(crate) fn refetch_context(
    deps: &WorkspaceDeps,
    content: &TabContent,
    path: &str,
    lines: usize,
) -> Result<DiffFile, WorkspaceError> {
    if !takes_context(&content.tab) {
        return Err(WorkspaceError::Failed(
            "Context expansion not available in this view".into(),
        ));
    }
    let mut file = content
        .diff
        .files
        .iter()
        .find(|file| file.path == path)
        .map(|file| DiffFile::clone(file))
        .ok_or_else(|| WorkspaceError::Failed(format!("{path} is not in the diff")))?;
    fetch_context(&*deps.ports().git, &content.tab, &mut file, lines)
        .map_err(|error| failed("fetch the file's context", error))?;
    Ok(file)
}

/// Parses the named lazy files of a loaded diff, each on its own copy, and
/// answers the ones a parse filled with their index in the section. With
/// `expand`, a compacted file is parsed in full too, and its path is answered
/// beside the files.
pub(crate) fn parse_files(
    deps: &WorkspaceDeps,
    tab: &ResolvedTab,
    diff: &DiffSection,
    paths: &[String],
    expand: bool,
) -> (Vec<(usize, DiffFile)>, Vec<String>) {
    let ports = deps.ports();
    let id = tab.identity();
    let mut expanded = Vec::new();
    let files = paths
        .iter()
        .filter_map(|path| {
            let index = diff.files.iter().position(|file| &file.path == path)?;
            let mut one = [(*diff.files[index]).clone()];
            if expand && one[0].compacted {
                let [mut file] = one;
                expand_file(deps, tab, &diff.meta.raw, &diff.meta.headers, &mut file).ok()?;
                expanded.push(file.path.clone());
                return Some((index, file));
            }
            let parsed = parse_lazy_file(
                &*ports.git,
                &id,
                &mut one,
                &diff.meta.headers,
                Some(&diff.meta.raw),
                0,
            );
            let [file] = one;
            parsed.then_some((index, file))
        })
        .collect();
    (files, expanded)
}

/// Parses a compacted file in full: from the raw
/// diff when the tab has no checkout to ask (a remote or local PR), from git
/// otherwise.
fn expand_file(
    deps: &WorkspaceDeps,
    tab: &ResolvedTab,
    raw: &str,
    headers: &[DiffFileHeader],
    file: &mut DiffFile,
) -> anyhow::Result<()> {
    if tab.identity().is_remote() || tab.pr_number.is_some() {
        let header = headers
            .iter()
            .find(|header| header.path == file.path)
            .ok_or_else(|| anyhow::anyhow!("{} is not in the diff", file.path))?;
        let parsed = er_core::diff::parse_file_at_offset(raw, header);
        file.hunks = parsed.hunks;
        file.adds = parsed.adds;
        file.dels = parsed.dels;
    } else {
        er_git::expand_compacted_file(
            file,
            &*deps.ports().git,
            &tab.repo_root,
            tab.mode.fetch_scope(),
            &tab.base_branch,
            tab.pr_head_ref.as_deref(),
        )?;
    }
    file.compacted = false;
    Ok(())
}
