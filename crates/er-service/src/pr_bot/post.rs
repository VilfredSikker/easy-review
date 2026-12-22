use anyhow::{anyhow, bail, Result};
use er_core::diff::parse_diff;
use er_core::pr_bot::{split_for_posting, PostedCounts};
use er_core::pr_bot_post::{
    bot_finding_comments, bot_summary_comments, incomplete_summary, plan_posts, plan_summary,
    DiffLineSet, PrBotFindingInput, SummaryAction,
};
use er_core::relocate::Side;
use er_github::ports::Ports;
use er_github::{review_batch_entry, with_gh_sentence, GhError, ReviewBatchEntry};

use super::PrTarget;

const LINE_COMMENTS_REFUSED: &str =
    "The new line comments could not be posted; the job log has GitHub's answer.";

pub struct PostInputs<'a> {
    pub complete: bool,
    pub findings: &'a [PrBotFindingInput],
    pub notes: Vec<String>,
    pub diff: &'a str,
    pub bot_login: &'a str,
}

pub fn post_findings(
    ports: &Ports,
    target: &PrTarget,
    inputs: PostInputs<'_>,
) -> Result<PostedCounts> {
    let github = &*ports.github;
    let (owner, repo, pr) = (target.owner.as_str(), target.repo.as_str(), target.pr);
    let commit = reviewed_head(ports, target)?;
    let mut counts = PostedCounts::default();
    let mut refused = None;
    let summary_body = if inputs.complete {
        let review_comments = github
            .pr_comments_remote(owner, repo, pr)
            .map_err(gh("list the pull request's review comments"))?;
        let existing = bot_finding_comments(
            review_comments
                .iter()
                .filter(|comment| comment.in_reply_to_id.is_none())
                .map(|comment| {
                    (
                        comment.id,
                        comment.user.login.as_str(),
                        comment.body.as_str(),
                    )
                }),
            inputs.bot_login,
        );
        let (important, summary) = split_for_posting(inputs.findings, inputs.notes);
        let diff_lines = DiffLineSet::from_files(&parse_diff(inputs.diff));
        let plan = plan_posts(&important, &existing, &diff_lines, summary.clone());

        let entries = plan
            .create
            .iter()
            .map(|comment| {
                review_batch_entry(
                    &comment.path,
                    comment.line_start,
                    comment.line_end,
                    Some(match comment.side {
                        Side::New => "RIGHT",
                        Side::Old => "LEFT",
                    }),
                    &comment.body,
                )
                .map_err(|error| anyhow!(error))
            })
            .collect::<Result<Vec<ReviewBatchEntry>>>()?;
        if !entries.is_empty() {
            refused = github
                .submit_review_remote(owner, repo, pr, &commit, &entries, "COMMENT", "")
                .map_err(gh("post the review's line comments"))
                .err();
        }
        for (id, body) in &plan.update {
            github
                .update_review_comment(owner, repo, *id, body, &target.repo_root)
                .map_err(gh("edit a line comment"))?;
        }
        for id in &plan.duplicates {
            github
                .delete_comment(owner, repo, *id, &target.repo_root)
                .map_err(gh("delete a duplicate line comment"))?;
        }
        counts.created = if refused.is_none() { entries.len() } else { 0 };
        counts.updated = plan.update.len();
        counts.unchanged = plan.unchanged.len();
        counts.no_longer_raised = plan.gone.len();
        counts.duplicates_deleted = plan.duplicates.len();
        if refused.is_some() {
            let mut told = summary;
            told.notes.push(LINE_COMMENTS_REFUSED.to_string());
            plan_posts(&important, &existing, &diff_lines, told).summary_body
        } else {
            plan.summary_body
        }
    } else {
        incomplete_summary(&inputs.notes)
    };

    let issue_comments = github
        .issue_comments(owner, repo, pr, None)
        .map_err(gh("list the pull request's comments"))?;
    let summaries = bot_summary_comments(
        issue_comments.iter().map(|comment| {
            (
                comment.id,
                comment.user.login.as_str(),
                comment.body.as_str(),
            )
        }),
        inputs.bot_login,
    );
    let summary = plan_summary(&summaries, summary_body);
    counts.summary = match &summary.action {
        SummaryAction::Create(body) => {
            github
                .post_general(owner, repo, pr, body, None)
                .map_err(gh("post the summary comment"))?;
            "created"
        }
        SummaryAction::Update(id, body) => {
            github
                .update_issue_comment(owner, repo, *id, body)
                .map_err(gh("edit the summary comment"))?;
            "updated"
        }
        SummaryAction::Unchanged(_) => "unchanged",
    };
    for id in &summary.duplicates {
        github
            .delete_issue_comment(owner, repo, *id)
            .map_err(gh("delete a duplicate summary comment"))?;
    }
    counts.duplicates_deleted += summary.duplicates.len();
    refused.map_or(Ok(counts), Err)
}

fn gh(what: &'static str) -> impl Fn(GhError) -> anyhow::Error {
    move |error| with_gh_sentence(format!("could not {what}"), error)
}

fn reviewed_head(ports: &Ports, target: &PrTarget) -> Result<String> {
    let local = ports
        .git
        .rev_parse_commit(&target.repo_root, "HEAD")
        .map_err(|error| anyhow!("cannot read the checkout's HEAD: {error}"))?;
    let head = ports
        .github
        .pr_head_oid_remote(&target.owner, &target.repo, target.pr)
        .map_err(gh("read the pull request's head"))?;
    if local.trim() != head.trim() {
        bail!(
            "the checkout is at {} but the pull request's head is {}; line comments are anchored to the reviewed commit, so check out the head commit",
            local.trim(),
            head.trim()
        );
    }
    Ok(head.trim().to_string())
}
