use er_service::front_end::ai::{annotation_store, CommentRef, CommentType};
use er_service::front_end::github_post::NO_PR_FOR_COMMENT;
use er_service::{
    AnnotationTarget, Command, ReviewEvent, ReviewLineTarget, SyncSource, TabContent,
    EARLIER_VERSION_POSTED,
};
use tui_textarea::TextArea;

use super::threads;
use super::tui_view::{PrKnown, TabViewState};
use crate::screen::view::SplitSide;

pub fn start_line(
    state: &mut TabViewState,
    content: &TabContent,
    known: PrKnown,
    split: Option<SplitSide>,
) -> Result<bool, String> {
    if known == PrKnown::Absent {
        return Err(NO_PR_FOR_COMMENT.to_string());
    }
    Ok(threads::start(
        state,
        content,
        CommentType::GitHubComment,
        split,
    ))
}

pub fn start_general(state: &mut TabViewState, known: PrKnown) -> Result<bool, String> {
    if known == PrKnown::Absent {
        return Err(NO_PR_FOR_COMMENT.to_string());
    }
    if state.sent.is_some() {
        return Ok(false);
    }
    let draft = &mut state.draft;
    draft.textarea = TextArea::default();
    draft.file.clear();
    draft.hunk = 0;
    draft.line = None;
    draft.line_end = None;
    draft.reply_to = None;
    draft.finding_ref = None;
    draft.kind = CommentType::GitHubComment;
    draft.review = false;
    draft.edit_id = None;
    draft.client_id = None;
    Ok(true)
}

pub fn submit(state: &mut TabViewState, content: &TabContent, body: String) -> Option<Command> {
    let draft = &mut state.draft;
    let context = content.context.clone();
    if draft
        .reply_to
        .as_deref()
        .is_some_and(|id| !posted(content, id))
    {
        return None;
    }
    let client_id = Some(
        draft
            .client_id
            .get_or_insert_with(|| annotation_store::new_annotation_id("c-"))
            .clone(),
    );
    let review_line = draft.line.filter(|_| draft.review);
    let command = if let Some(line_num) = review_line {
        Command::AddPendingReviewComment {
            context,
            target: ReviewLineTarget {
                file: draft.file.clone(),
                line_num,
                line_num_end: draft.line_end,
                side: draft.side.clone(),
            },
            body: body.clone(),
            expected_head: content.pr.head_oid.clone().unwrap_or_default(),
        }
    } else if let Some(parent_id) = draft.reply_to.clone() {
        Command::ReplyToGithubThread {
            context,
            parent_id,
            body: body.clone(),
            client_id,
        }
    } else if draft.file.is_empty() {
        Command::PostGithubPrComment {
            context,
            body: body.clone(),
            client_id,
        }
    } else {
        Command::AddComment {
            context,
            target: AnnotationTarget {
                file: draft.file.clone(),
                hunk_idx: draft.hunk,
                line_num: draft.line,
                line_num_end: draft.line_end,
            },
            body: body.clone(),
            side: draft.side.clone(),
            client_id,
        }
    };
    state.sent = Some(body);
    Some(command)
}

fn posted(content: &TabContent, id: &str) -> bool {
    matches!(
        content.ai.state.find_comment(id),
        Some(CommentRef::GithubComment(row)) if row.github_id.is_some()
    )
}

pub fn delete(content: &TabContent, id: String) -> Command {
    let context = content.context.clone();
    if posted(content, &id) {
        Command::DeleteGithubComment { context, id }
    } else {
        Command::DeleteThread { context, id }
    }
}

pub fn landed(state: &mut TabViewState) -> Option<&'static str> {
    state.sent.take()?;
    state.draft.textarea = TextArea::default();
    state.draft.client_id = None;
    Some(if state.draft.review {
        "Comment added to your pending review"
    } else {
        "Comment posted to GitHub"
    })
}

pub fn refused(state: &mut TabViewState, message: &str) {
    state.sent = None;
    if message == EARLIER_VERSION_POSTED {
        state.draft.client_id = None;
    }
}

pub fn sync(content: &TabContent) -> Command {
    Command::SyncGithubComments {
        context: content.context.clone(),
        source: SyncSource::Manual { force: true },
    }
}

pub fn synced(github_count: usize, local_count: usize, refreshed: bool) -> String {
    let notice = format!("GitHub sync: {github_count} from GitHub, {local_count} local kept");
    if refreshed {
        format!("{notice}, PR status refreshed")
    } else {
        notice
    }
}

pub fn known_after_refusal(message: &str) -> Option<PrKnown> {
    (message == NO_PR_FOR_COMMENT).then_some(PrKnown::Absent)
}

pub fn approve(content: &TabContent, expected_head: String) -> Command {
    Command::SubmitGithubPrDecision {
        context: content.context.clone(),
        event: ReviewEvent::Approve,
        summary: String::new(),
        expected_head,
    }
}
