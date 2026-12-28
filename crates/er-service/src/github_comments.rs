//! GitHub comment creates and promotes, run as actor effects.
//!
//! The create reuses the shared session (begin off-lock, execute through the
//! poster, finish) and the shared sidecar writer. The promote
//! effects post first and remove the source only once GitHub holds the comment,
//! so a failure keeps the source and the next attempt adopts the post.

use er_core::annotations::PrivateAnnotation;
use er_core::annotations::WrittenPayload;
use er_core::diff::{parse_diff, DiffFile};
use er_core::tab_identity::{own_diff, DiffMode};
use er_store::{Loaded, Scope};

use crate::annotations::{failed, fetch_raw, Written};
use crate::content::{ContentPatch, TabContent};
use crate::deps::WorkspaceDeps;
use crate::error::WorkspaceError;
use crate::github_posts::post::{
    execute_comment_post, new_client_id, resolve_post_target_with, GhCommentPoster,
    GitHubPostRequest,
};
use crate::github_posts::session::{NewGitHubComment, PostBegin};
use crate::github_sync::post_context;
use crate::protocol::{AnnotationTarget, Command, TabContext};

pub(crate) struct PostedComment {
    id: String,
    /// The request, so a failed source removal can be reconciled on retry.
    pub(crate) request: GitHubPostRequest,
    /// A retry adopted an earlier post whose body differs from this one.
    kept_earlier_body: bool,
}

fn comments_payload(ctx: &TabContext) -> Option<er_core::annotations::ErGithubComments> {
    let scope = Scope::dir(&ctx.comments_dir).ok()?;
    match er_store::kinds::annotation_store::load_github_comments(
        &er_store::layout::store(),
        &scope,
    ) {
        Ok(Loaded::Found(stored)) => Some(stored.value),
        _ => None,
    }
}

fn stored_comments(ctx: &TabContext) -> ContentPatch {
    comments_payload(ctx).map_or(ContentPatch::Several(Vec::new()), |comments| {
        ContentPatch::stored_sidecar(&ctx.comments_dir, WrittenPayload::Comments(comments))
    })
}

fn stored_threads(ctx: &TabContext) -> ContentPatch {
    let store = er_store::layout::store();
    let mut patches = vec![stored_comments(ctx)];
    if let Ok(scope) = Scope::dir(&ctx.er_dir) {
        if let Ok(Loaded::Found(stored)) =
            er_store::kinds::annotation_store::load_questions(&store, &scope)
        {
            patches.push(ContentPatch::stored_sidecar(
                &ctx.er_dir,
                WrittenPayload::Questions(stored.value),
            ));
        }
        if let Ok(Loaded::Found(stored)) =
            er_store::kinds::annotation_store::load_notes(&store, &scope)
        {
            patches.push(ContentPatch::stored_sidecar(
                &ctx.er_dir,
                WrittenPayload::Notes(stored.value),
            ));
        }
    }
    ContentPatch::Several(patches)
}

pub(crate) fn post(
    deps: &WorkspaceDeps,
    ctx: &TabContext,
    intent: NewGitHubComment,
    client_id: Option<String>,
) -> Result<PostedComment, WorkspaceError> {
    // Only a line comment anchors to the diff; a reply or a PR-wide comment
    // posts even when the diff cannot be read.
    let files = match &intent {
        NewGitHubComment::Line { .. } => parse_diff(&fetch_raw(deps, ctx)?),
        NewGitHubComment::Reply { .. } | NewGitHubComment::General { .. } => Vec::new(),
    };
    post_with(deps, ctx, intent, client_id, &files)
}

pub(crate) fn post_with(
    deps: &WorkspaceDeps,
    ctx: &TabContext,
    intent: NewGitHubComment,
    client_id: Option<String>,
    files: &[DiffFile],
) -> Result<PostedComment, WorkspaceError> {
    post_pinned(deps, ctx, intent, client_id, files, None)
}

fn post_pinned(
    deps: &WorkspaceDeps,
    ctx: &TabContext,
    intent: NewGitHubComment,
    client_id: Option<String>,
    files: &[DiffFile],
    expected_head: Option<String>,
) -> Result<PostedComment, WorkspaceError> {
    let diff_file = match &intent {
        NewGitHubComment::Line { file, .. } => files.iter().find(|f| f.path == *file),
        NewGitHubComment::Reply { .. } | NewGitHubComment::General { .. } => None,
    };
    let post_ctx = post_context(ctx);
    let pr = resolve_post_target_with(&*deps.ports().github, &*deps.ports().git, &post_ctx)
        .map_err(|error| WorkspaceError::Failed(error.to_string()))?;
    let client_id = client_id
        .filter(|id| !id.is_empty())
        .unwrap_or_else(new_client_id);
    let comments = comments_payload(ctx);
    let session = deps.post_session();
    let ticket = {
        let mut guard = session
            .lock()
            .map_err(|_| failed("lock the post session", "poisoned"))?;
        guard
            .begin(
                intent,
                PostBegin {
                    active: post_ctx.clone(),
                    ctx: post_ctx,
                    pr,
                    comments: comments.as_ref(),
                    diff_file,
                    comments_dir: &ctx.comments_dir,
                    branch_diff_hash: ctx.branch_diff_hash.clone(),
                    diff_hash: ctx.diff_hash.clone(),
                    client_id,
                    expected_head,
                    head_oid: ctx.head_oid.clone(),
                },
            )
            .map_err(|error| WorkspaceError::Failed(error.to_string()))?
    };
    let request = ticket.request.clone();
    let poster = GhCommentPoster::new(deps.ports().github.clone());
    let execution = execute_comment_post(&poster, &ticket.request, ticket.pending.as_ref());
    let record = {
        let mut guard = session
            .lock()
            .map_err(|_| failed("lock the post session", "poisoned"))?;
        guard
            .finish(ticket, execution)
            .map_err(|error| WorkspaceError::Failed(error.to_string()))?
    };
    // The pull's cached comment list is stale whether or not a row was recorded;
    // a warm cache would drop this comment from the sidecar on the next pull.
    deps.ports().github.invalidate_comments();
    let id = record
        .posted
        .store_id
        .clone()
        .unwrap_or_else(|| request.client_id.clone());
    let kept_earlier_body = record.posted.kept_earlier_body;
    Ok(PostedComment {
        id,
        request,
        kept_earlier_body,
    })
}

/// The refusal of a create whose retry adopted an earlier post with another
/// body. A front end drops its client id on it, so sending the edit again
/// posts it as a new comment.
pub const EARLIER_VERSION_POSTED: &str = "Your earlier version was posted; this edit was not";

/// A create reports an adopted earlier body, so the composer keeps the edit.
/// The promotes ignore it: GitHub holds the comment and the source must go.
fn created_id(posted: PostedComment) -> Result<String, WorkspaceError> {
    if posted.kept_earlier_body {
        return Err(WorkspaceError::Failed(EARLIER_VERSION_POSTED.to_string()));
    }
    Ok(posted.id)
}

pub(crate) fn add_comment(
    deps: &WorkspaceDeps,
    ctx: &TabContext,
    target: &AnnotationTarget,
    body: &str,
    side: Option<String>,
    client_id: Option<String>,
) -> Written<String> {
    let intent = NewGitHubComment::line(
        target.file.clone(),
        target.hunk_idx,
        target.line_num,
        target.line_num_end,
        side,
        body.to_string(),
    );
    let id = post(deps, ctx, intent, client_id).and_then(created_id)?;
    Ok((id, stored_comments(ctx)))
}

pub(crate) fn reply_to_github_thread(
    deps: &WorkspaceDeps,
    ctx: &TabContext,
    parent_id: &str,
    body: &str,
    client_id: Option<String>,
) -> Written<String> {
    let intent = NewGitHubComment::reply(parent_id.to_string(), body.to_string());
    let id = post(deps, ctx, intent, client_id).and_then(created_id)?;
    Ok((id, stored_comments(ctx)))
}

pub(crate) fn set_github_thread_resolved(
    deps: &WorkspaceDeps,
    ctx: &TabContext,
    id: &str,
    resolved: bool,
) -> Written<String> {
    let comments = comments_payload(ctx)
        .ok_or_else(|| WorkspaceError::Failed("the comments file is missing".to_string()))?;
    let row = comments
        .comments
        .iter()
        .find(|comment| comment.id == id)
        .ok_or_else(|| WorkspaceError::Failed(format!("Comment not found: {id}")))?;
    let github_id = row.github_id.ok_or_else(|| {
        WorkspaceError::Failed(
            "This comment is not on GitHub, so its thread cannot be resolved there".to_string(),
        )
    })?;
    let (owner, repo, number) = comments
        .github
        .as_ref()
        .and_then(|pr| Some((pr.owner.as_str(), pr.repo.as_str(), pr.pr_number?)))
        .ok_or_else(|| {
            WorkspaceError::Failed(
                "This comment's pull request is not recorded; pull comments first".to_string(),
            )
        })?;
    let github = &deps.ports().github;
    github
        .set_review_thread_resolved(owner, repo, number, github_id, resolved)
        .map_err(|error| {
            let verb = if resolved { "resolve" } else { "unresolve" };
            WorkspaceError::Failed(format!("Failed to {verb} the thread on GitHub: {error}"))
        })?;
    github.invalidate_comments();
    crate::annotations::set_github_row_resolved(ctx, id, resolved)
}

pub(crate) fn resolve_thread(deps: &WorkspaceDeps, ctx: &TabContext, id: &str) -> Written<String> {
    let posted = comments_payload(ctx).is_some_and(|comments| {
        comments.github.is_some()
            && comments
                .comments
                .iter()
                .any(|comment| comment.id == id && comment.github_id.is_some())
    });
    if posted {
        set_github_thread_resolved(deps, ctx, id, true)
    } else {
        crate::annotations::resolve_thread(ctx, id)
    }
}

/// Deletes a posted comment's posted replies on GitHub, then the comment,
/// then the thread's local rows. A refused delete removes no row, and since
/// the root goes last a failure leaves it on GitHub with the thread whole. A
/// retry finds the already-deleted replies gone, which the port accepts.
pub(crate) fn delete_github_comment(
    deps: &WorkspaceDeps,
    ctx: &TabContext,
    id: &str,
) -> Written<String> {
    let comments = comments_payload(ctx)
        .ok_or_else(|| WorkspaceError::Failed("the comments file is missing".to_string()))?;
    let root = comments
        .comments
        .iter()
        .find(|comment| comment.id == id)
        .ok_or_else(|| WorkspaceError::Failed(format!("Comment not found: {id}")))?;
    if let Some(root_id) = root.github_id {
        let pr = comments.github.as_ref().ok_or_else(|| {
            WorkspaceError::Failed(
                "This comment's pull request is not recorded; pull comments first".to_string(),
            )
        })?;
        let ids: Vec<u64> = comments
            .comments
            .iter()
            .filter(|comment| comment.in_reply_to.as_deref() == Some(id))
            .filter_map(|comment| comment.github_id)
            .chain(std::iter::once(root_id))
            .collect();
        let github = &deps.ports().github;
        let mut deleted = 0;
        let mut refused = None;
        for github_id in &ids {
            match github.delete_comment(&pr.owner, &pr.repo, *github_id, &ctx.repo_root) {
                Ok(()) => deleted += 1,
                Err(error) => {
                    refused = Some(error);
                    break;
                }
            }
        }
        // The pull's cached list still holds whatever went.
        if deleted > 0 {
            github.invalidate_comments();
        }
        let replies = ids.len() - 1;
        match refused {
            // Only the comment was posted, so its refusal says enough.
            Some(error) if replies == 0 => return Err(error.into()),
            Some(error) if deleted == replies => {
                return Err(WorkspaceError::Failed(format!(
                    "Deleted {deleted} of {replies} replies on GitHub; GitHub refused the comment itself: {error}. Send the delete again to retry it."
                )))
            }
            Some(error) => {
                return Err(WorkspaceError::Failed(format!(
                    "Deleted {deleted} of {replies} replies on GitHub; GitHub refused the next one, so it and the comment stay: {error}. Delete that reply on GitHub, then send the delete again."
                )))
            }
            None => {}
        }
    }
    crate::annotations::delete_thread(ctx, id)
}

/// Edits a comment on GitHub first, and writes the local row only once GitHub
/// took it; a row that was never posted, or has no PR recorded, is edited
/// locally.
pub(crate) fn update_github_comment(
    deps: &WorkspaceDeps,
    ctx: &TabContext,
    id: &str,
    body: &str,
) -> Written<String> {
    let text = body.trim();
    if er_core::pr_bot_post::without_marker(text).trim().is_empty() {
        return Err(WorkspaceError::Failed("Message cannot be empty".into()));
    }
    let comments = comments_payload(ctx)
        .ok_or_else(|| WorkspaceError::Failed("the comments file is missing".to_string()))?;
    let row = comments
        .comments
        .iter()
        .find(|comment| comment.id == id)
        .ok_or_else(|| WorkspaceError::Failed(format!("Comment not found: {id}")))?;
    // The local write's own refusals, checked before GitHub is touched.
    if row.author == "ai" {
        return Err(WorkspaceError::Failed(
            "Cannot edit AI-generated text".into(),
        ));
    }
    if !row.author.is_empty() && row.author != "You" {
        return Err(WorkspaceError::Failed(
            "Can only edit your own messages".into(),
        ));
    }
    let text = er_core::pr_bot_post::keeping_marker(&row.comment, text);
    if let (Some(github_id), Some(pr)) = (row.github_id, comments.github.as_ref()) {
        let github = &deps.ports().github;
        github
            .update_review_comment(&pr.owner, &pr.repo, github_id, &text, &ctx.repo_root)
            .map_err(|error| {
                WorkspaceError::Failed(format!("Failed to update comment: {error}"))
            })?;
        // The pull's cached list still holds the old body.
        github.invalidate_comments();
    }
    crate::annotations::update_thread_message(ctx, id, &text)
}

/// The edit of one thread message. A question or note is local; any other
/// id is a comments-sidecar row, and its effect reads the stored row to
/// decide whether GitHub is edited first, so a page or frame that has not
/// loaded the row yet cannot skip GitHub.
pub fn edit_message(context: TabContext, id: String, body: String) -> Command {
    if id.starts_with("q-") || id.starts_with("n-") {
        Command::UpdateThreadMessage { context, id, body }
    } else {
        Command::UpdateGithubComment { context, id, body }
    }
}

fn private_items<'a>(
    state: &'a er_core::ai_state::AiState,
    id: &str,
) -> Result<(&'a [PrivateAnnotation], &'a PrivateAnnotation), WorkspaceError> {
    if id.starts_with("n-") {
        let notes = state
            .notes
            .as_ref()
            .ok_or_else(|| WorkspaceError::Failed("No notes loaded".to_string()))?;
        let note = notes
            .notes
            .iter()
            .find(|note| note.id == id)
            .ok_or_else(|| WorkspaceError::Failed(format!("Note not found: {id}")))?;
        Ok((notes.notes.as_slice(), note))
    } else {
        let questions = state
            .questions
            .as_ref()
            .ok_or_else(|| WorkspaceError::Failed("No questions loaded".to_string()))?;
        let question = questions
            .questions
            .iter()
            .find(|question| question.id == id)
            .ok_or_else(|| WorkspaceError::Failed(format!("Question not found: {id}")))?;
        Ok((questions.questions.as_slice(), question))
    }
}

pub(crate) fn promote_to_comment(
    deps: &WorkspaceDeps,
    ctx: &TabContext,
    id: &str,
    body: Option<String>,
) -> Written<String> {
    let state = er_store::kinds::loader::load_ai_state(&ctx.er_dir, &ctx.diff_hash, None);
    let (items, item) = private_items(&state, id)?;
    let promoted = er_core::promote::promote_to_github(item, items, body)
        .map_err(|error| WorkspaceError::Failed(error.to_string()))?;
    let posted = post(
        deps,
        ctx,
        NewGitHubComment::from(promoted),
        Some(format!("c-promote-{id}")),
    )?;
    // The source is replaced only once GitHub holds the comment, so a failure
    // keeps it and a retry adopts the post.
    let removed = match crate::annotations::delete_thread(ctx, id) {
        Ok((_, removed)) => removed,
        Err(error) => {
            remember_for_retry(deps, posted.request);
            return Err(error);
        }
    };
    Ok((
        posted.id,
        ContentPatch::Several(vec![removed, stored_comments(ctx)]),
    ))
}

pub(crate) fn promote_finding_to_comment(
    deps: &WorkspaceDeps,
    ctx: &TabContext,
    shown: Option<&TabContent>,
    finding_id: &str,
    body: Option<String>,
) -> Written<String> {
    let mut state = er_store::kinds::loader::load_ai_state(&ctx.er_dir, &ctx.diff_hash, None);
    if let Some(content) = shown {
        content
            .attach_over(&content.diff.files, None)
            .in_memory(&mut state);
    }
    let review = state
        .review
        .as_ref()
        .ok_or_else(|| WorkspaceError::Failed("No AI review loaded".to_string()))?;
    let (file, finding) = review
        .files
        .iter()
        .find_map(|(path, file)| {
            file.findings
                .iter()
                .find(|finding| finding.id == finding_id)
                .map(|finding| (path, finding))
        })
        .ok_or_else(|| WorkspaceError::Failed(format!("Finding not found: {finding_id}")))?;
    let renamed = shown.is_some_and(|content| {
        state.renamed_from.values().any(|old| old == file)
            && !content.diff.files.iter().any(|shown| &shown.path == file)
    });
    if renamed {
        return Err(WorkspaceError::Failed(format!(
            "{file} was renamed in this diff; the finding cannot be posted to its new path yet"
        )));
    }
    let unparsed = shown.is_some_and(|content| {
        content.diff.meta.lazy
            && content
                .diff
                .files
                .iter()
                .any(|shown| &shown.path == file && shown.hunks.is_empty() && !shown.compacted)
    });
    if unparsed {
        return Err(WorkspaceError::Failed(format!(
            "{file} is not parsed yet; open it before posting the finding"
        )));
    }
    let source = (file.clone(), finding.clone());
    let replies = er_core::ai_state::collect_finding_promote_replies(&state, finding_id);
    let promoted =
        er_core::promote::promote_finding(file, finding, &replies, body, suggest_view(shown))
            .map_err(|error| WorkspaceError::Failed(error.to_string()))?
            .marked(finding);
    let expected_head = promoted.expected_head().map(str::to_string);
    let files = parse_diff(&fetch_raw(deps, ctx)?);
    let posted = post_pinned(
        deps,
        ctx,
        NewGitHubComment::from(promoted),
        Some(format!("c-promote-finding-{finding_id}")),
        &files,
        expected_head,
    )?;
    // The finding is removed only once GitHub holds the comment, so a failure
    // keeps it and a retry adopts the post.
    if let Err(error) =
        er_store::kinds::finding_cleanup::remove_finding_from_sidecars(&ctx.er_dir, finding_id)
    {
        remember_for_retry(deps, posted.request);
        return Err(WorkspaceError::Failed(format!(
            "Failed to remove finding after promote: {error}"
        )));
    }
    let _ = er_store::kinds::finding_cleanup::delete_threads_linked_to_finding(
        &ctx.er_dir,
        &ctx.comments_dir,
        finding_id,
    );
    let mut promotions = er_store::kinds::promotions::load_finding_promotions(&ctx.er_dir);
    if promotions.remove(finding_id).is_some() {
        let _ = er_store::kinds::promotions::save_finding_promotions(&ctx.er_dir, &promotions);
    }
    let promoted_at = er_core::clock::now_rfc3339();
    if let Err(error) =
        er_store::kinds::review_rounds::update_review_rounds(&ctx.er_dir, |rounds| {
            er_core::review_rounds::mark_promoted(rounds, &source.0, &source.1, &promoted_at);
        })
    {
        log::warn!("promote: could not mark the finding promoted in review-rounds.json: {error}");
    }
    // The review the finding left merges several sidecars, so the actor reads
    // each reader's AI state again rather than patching one file.
    Ok((posted.id, stored_threads(ctx)))
}

pub(crate) fn suggest_view(shown: Option<&TabContent>) -> er_core::promote::SuggestView<'_> {
    match shown {
        Some(content) if shows_the_pr_diff(&content.tab) => {
            er_core::promote::SuggestView::Pr(content.diff.meta.preview_head_oid.as_deref())
        }
        _ => er_core::promote::SuggestView::NotPr,
    }
}

fn shows_the_pr_diff(tab: &er_core::tab_identity::ResolvedTab) -> bool {
    match tab.mode {
        DiffMode::PrDiff => true,
        DiffMode::Tour => false,
        mode => tab.identity().is_remote() && !own_diff(mode),
    }
}

fn remember_for_retry(deps: &WorkspaceDeps, request: GitHubPostRequest) {
    if let Ok(mut session) = deps.post_session().lock() {
        session.remember_posted_for_retry(request);
    }
}
