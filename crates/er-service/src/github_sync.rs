//! GitHub reads the actor applies: the comment sync and the pending review.
//!
//! An effect here calls GitHub and returns a [`Fetched`] value; [`apply`] runs
//! on the actor thread. A sync's sidecar write happens in `apply`, never in
//! the effect, so the actor is the one writer of the pulled comments.

use er_core::annotations::WrittenPayload;
use er_core::diff::parse_diff;
use er_store::{ArtifactStore, Scope};

use crate::actor::WorkspaceDeps;
use crate::annotations::{failed, fetch_raw_with};
use crate::content::ContentPatch;
use crate::github_posts::post::{resolve_post_target_with, CommentPostContext, GitHubPostError};
use crate::github_posts::sync::{
    apply_comment_sync, fetch_comment_sync, CommentSyncContext, FetchedCommentSync,
};
use crate::handle::WorkspaceError;
use crate::protocol::{Event, PrRef, Reply, SyncSource, TabContext};

pub(crate) enum Fetched {
    CommentSync(Box<FetchedSync>),
    /// The viewer's pending review. `changed` when the effect wrote to it
    /// before reading it back; a plain read publishes nothing.
    PendingReview {
        context: TabContext,
        pr: PrRef,
        review: er_github::PendingReview,
        changed: bool,
    },
    ReviewSubmitted {
        context: TabContext,
        pr: PrRef,
    },
    /// A PR-level comment, or a bare decision when `decision`, was posted.
    Posted {
        context: TabContext,
        pr: PrRef,
        decision: bool,
    },
}

pub(crate) struct FetchedSync {
    context: TabContext,
    sync: CommentSyncContext,
    fetched: FetchedCommentSync,
    /// Resolved by the effect, so the actor's write needs no environment.
    store: ArtifactStore,
}

pub(crate) struct Applied {
    pub(crate) reply: Reply,
    pub(crate) event: Option<Event>,
    pub(crate) patch: Option<ContentPatch>,
}

/// Applies a fetch on the actor thread. A sync writes the sidecar here.
pub(crate) fn apply(fetched: Fetched) -> Result<Applied, WorkspaceError> {
    match fetched {
        Fetched::CommentSync(sync) => {
            let FetchedSync {
                context,
                sync,
                fetched,
                store,
            } = *sync;
            let result = apply_comment_sync(&store, &sync, fetched)
                .map_err(|error| failed("write the pulled comments", error))?;
            let patch = ContentPatch::stored_sidecar(
                &context.comments_dir,
                WrittenPayload::Comments(result.gc),
            );
            Ok(Applied {
                reply: Reply::CommentsSynced {
                    github_count: result.github_count,
                    local_count: result.local_count,
                },
                event: Some(Event::CommentsSynced {
                    context,
                    github_count: result.github_count,
                    local_count: result.local_count,
                }),
                patch: Some(patch),
            })
        }
        Fetched::PendingReview {
            context,
            pr,
            review,
            changed,
        } => Ok(Applied {
            reply: Reply::PendingReview { pr, review },
            event: changed.then_some(Event::PendingReviewChanged { context }),
            patch: None,
        }),
        Fetched::ReviewSubmitted { context, pr } => Ok(Applied {
            reply: Reply::ReviewSubmitted { pr },
            event: Some(Event::PendingReviewChanged { context }),
            patch: None,
        }),
        Fetched::Posted {
            context,
            pr,
            decision,
        } => Ok(Applied {
            reply: if decision {
                Reply::ReviewSubmitted { pr }
            } else {
                Reply::CommentPosted { pr }
            },
            event: Some(Event::CommentPosted { context }),
            patch: None,
        }),
    }
}

pub(crate) fn post_context(ctx: &TabContext) -> CommentPostContext {
    CommentPostContext {
        repo_root: ctx.repo_root.clone(),
        is_remote: ctx.is_remote,
        remote_repo: ctx.remote_repo.clone(),
        pr_number: ctx.pr_number,
    }
}

/// The tab's PR, resolved through the ports the way a comment create
/// resolves it.
pub(crate) fn pr_target(deps: &WorkspaceDeps, ctx: &TabContext) -> Result<PrRef, WorkspaceError> {
    pr_target_with(deps, &*deps.ports().github, ctx)
}

pub(crate) fn pr_target_with(
    deps: &WorkspaceDeps,
    github: &dyn er_github::GitHub,
    ctx: &TabContext,
) -> Result<PrRef, WorkspaceError> {
    let pr = resolve_post_target_with(github, &*deps.ports().git, &post_context(ctx)).map_err(
        |error| match error {
            GitHubPostError::NotPosted(message) => WorkspaceError::Failed(message),
            other => WorkspaceError::Failed(other.to_string()),
        },
    )?;
    Ok(PrRef {
        owner: pr.owner,
        repo: pr.repo,
        number: pr.pr,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DiffKey {
    owner: String,
    repo: String,
    number: u64,
    scope: String,
    base_branch: String,
    tab_diff_hash: String,
}

const DIFFS_KEPT: usize = 8;

static DIFFS_AT_HEAD: std::sync::LazyLock<
    std::sync::Mutex<std::collections::VecDeque<(DiffKey, String, String)>>,
> = std::sync::LazyLock::new(Default::default);

fn diff_comes_from_github(ctx: &TabContext) -> bool {
    ctx.remote_repo.is_some()
        || (ctx.local_branch_view.is_some()
            && ctx.checkout_root.is_none()
            && ctx.pr_number.is_some())
}

fn diff_at_head(
    key: DiffKey,
    head: &str,
    fetch: impl FnOnce() -> Result<String, WorkspaceError>,
) -> Result<String, WorkspaceError> {
    let kept = |diffs: &std::collections::VecDeque<(DiffKey, String, String)>| {
        diffs
            .iter()
            .find(|(k, h, _)| *k == key && h == head)
            .map(|(_, _, raw)| raw.clone())
    };
    let lock = || {
        DIFFS_AT_HEAD
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    if let Some(raw) = kept(&lock()) {
        return Ok(raw);
    }
    let raw = fetch()?;
    let mut diffs = lock();
    diffs.retain(|(k, _, _)| *k != key);
    diffs.push_back((key, head.to_string(), raw.clone()));
    while diffs.len() > DIFFS_KEPT {
        diffs.pop_front();
    }
    Ok(raw)
}

/// Reads the tab's PR comments and overview. The diff the comments anchor to
/// is read here through the ports, so the command carries only the tab.
pub(crate) fn fetch_sync(
    deps: &WorkspaceDeps,
    context: TabContext,
    source: SyncSource,
) -> Result<Fetched, WorkspaceError> {
    let ports = match source {
        SyncSource::Background { .. } => deps.ports().background(),
        SyncSource::Manual { .. } => deps.ports().clone(),
    };
    let github = ports.github.clone();
    let pr = pr_target_with(deps, &*github, &context)?;
    let raw = match &source {
        SyncSource::Background {
            head_oid: Some(head),
        } if diff_comes_from_github(&context) => {
            let key = DiffKey {
                owner: pr.owner.clone(),
                repo: pr.repo.clone(),
                number: pr.number,
                scope: context.scope.clone(),
                base_branch: context.base_branch.clone(),
                tab_diff_hash: context.branch_diff_hash.clone(),
            };
            diff_at_head(key, head, || fetch_raw_with(&ports, &context))?
        }
        _ => fetch_raw_with(&ports, &context)?,
    };
    let anchor_hash = er_core::hash::compute_diff_hash(&raw);
    // The fetched diff is the branch diff on a branch tab; a staged or
    // unstaged tab keeps the branch hash it was given.
    let diff_hash = if context.scope == "branch" || context.branch_diff_hash.is_empty() {
        anchor_hash.clone()
    } else {
        context.branch_diff_hash.clone()
    };
    let store = er_store::layout::store();
    let scope = Scope::dir(&context.comments_dir)
        .map_err(|error| failed("open the comments bucket", error))?;
    let comments_path = er_store::kinds::annotation_store::path_of::<
        er_core::annotations::ErGithubComments,
    >(&store, &scope)
    .map_err(|error| failed("resolve the comments file", error))?
    .to_string_lossy()
    .into_owned();
    let sync = CommentSyncContext {
        owner: pr.owner,
        repo_name: pr.repo,
        pr_number: pr.number,
        is_remote: context.is_remote,
        repo_root: context.repo_root.clone(),
        comments_path,
        diff_hash,
        anchor_hash,
        files: parse_diff(&raw),
        pr_number_for_overview: context.pr_number,
        github: github.clone(),
    };
    let use_cache = match source {
        SyncSource::Manual { force } => {
            if force {
                github.invalidate_comments();
            }
            true
        }
        SyncSource::Background { .. } => false,
    };
    let fetched = fetch_comment_sync(&sync, use_cache)?;
    if matches!(source, SyncSource::Background { .. }) {
        // This read supersedes any cached bundle, so a manual pull within the
        // bundle's lifetime cannot go back to an older one.
        github.invalidate_comments();
    }
    Ok(Fetched::CommentSync(Box::new(FetchedSync {
        context,
        sync,
        fetched,
        store,
    })))
}

#[cfg(test)]
mod diff_at_head_tests {
    use super::*;

    fn key(n: u64) -> DiffKey {
        DiffKey {
            owner: "diff-at-head".into(),
            repo: "r".into(),
            number: n,
            scope: "branch".into(),
            base_branch: "main".into(),
            tab_diff_hash: "h1".into(),
        }
    }

    #[test]
    fn a_diff_is_read_once_per_head() {
        let mut reads = 0;
        let mut read = |raw: &str| {
            reads += 1;
            Ok::<_, WorkspaceError>(raw.to_string())
        };
        assert_eq!(diff_at_head(key(1), "a", || read("one")).unwrap(), "one");
        assert_eq!(diff_at_head(key(1), "a", || read("two")).unwrap(), "one");
        assert_eq!(
            diff_at_head(key(1), "b", || read("three")).unwrap(),
            "three"
        );
        assert_eq!(reads, 2);
    }

    #[test]
    fn a_retargeted_base_reads_again_at_the_same_head() {
        let mut reads = 0;
        let mut read = |raw: &str| {
            reads += 1;
            Ok::<_, WorkspaceError>(raw.to_string())
        };
        assert_eq!(diff_at_head(key(3), "a", || read("old")).unwrap(), "old");
        let retargeted = DiffKey {
            base_branch: "release".into(),
            ..key(3)
        };
        assert_eq!(
            diff_at_head(retargeted.clone(), "a", || read("new")).unwrap(),
            "new"
        );
        let reloaded = DiffKey {
            tab_diff_hash: "h2".into(),
            ..retargeted
        };
        assert_eq!(
            diff_at_head(reloaded, "a", || read("newer")).unwrap(),
            "newer"
        );
        assert_eq!(reads, 3);
    }

    #[test]
    fn a_failed_read_is_not_kept() {
        let failed = diff_at_head(key(2), "a", || Err(WorkspaceError::Failed("no".into())));
        assert!(failed.is_err());
        assert_eq!(diff_at_head(key(2), "a", || Ok("ok".into())).unwrap(), "ok");
    }
}
