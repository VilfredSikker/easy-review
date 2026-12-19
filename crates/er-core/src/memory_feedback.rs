use std::collections::{BTreeSet, HashMap, HashSet};

use crate::accepted_findings::AcceptedFindings;
use crate::annotations::{ErGithubComments, GithubComment};
use crate::dispositions::{DispositionKind, FindingDispositions};
use crate::identity::no_repeat_key;
use crate::pr_bot_post::parse_marker;
use crate::review::Finding;

pub const FEEDBACK_EXCERPT_MAX_CHARS: usize = 280;
pub const FEEDBACK_MAX_EVENTS: usize = 5000;
const REPLY_CHAIN_MAX_DEPTH: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FeedbackKind {
    Dismissed,
    Resolved,
    Accepted,
    ValidationReply,
    GithubReply,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FeedbackScope {
    Pr { number: u64 },
    Branch { branch: String, bucket: String },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FeedbackSubject {
    Finding {
        id: String,
    },
    Response {
        finding_id: String,
        response_id: String,
    },
    Comment {
        id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedbackEvent {
    pub kind: FeedbackKind,
    pub scope: FeedbackScope,
    pub subject: FeedbackSubject,
    pub repeat_key: String,
    pub file: String,
    pub excerpt: String,
    pub reason: Option<String>,
    pub disposition: Option<DispositionKind>,
    pub author: Option<String>,
    pub at: String,
}

#[derive(Debug, Clone, Default)]
pub struct BucketSignals {
    pub dispositions: Option<FindingDispositions>,
    pub accepted: Option<AcceptedFindings>,
    pub findings: Vec<(String, Finding)>,
    pub github_comments: Option<ErGithubComments>,
}

pub fn bucket_events(scope: &FeedbackScope, bucket: &BucketSignals) -> Vec<FeedbackEvent> {
    let mut events = Vec::new();
    let fixed_ids = bucket
        .dispositions
        .as_ref()
        .map(|held| disposition_events(scope, held, &mut events))
        .unwrap_or_default();
    let accepted_findings: Vec<(&str, &Finding)> = bucket
        .accepted
        .iter()
        .flat_map(|accepted| &accepted.findings)
        .map(|row| (row.file.as_str(), &row.finding))
        .collect();
    if let Some(accepted) = &bucket.accepted {
        for row in &accepted.findings {
            events.push(finding_event(
                FeedbackKind::Accepted,
                scope,
                &row.file,
                &row.finding,
                &row.accepted_at,
            ));
        }
    }
    let reviewed = bucket
        .findings
        .iter()
        .map(|(file, finding)| (file.as_str(), finding));
    for (file, finding) in reviewed.chain(accepted_findings) {
        if finding.resolved && !fixed_ids.contains(finding.id.as_str()) {
            events.push(finding_event(
                FeedbackKind::Resolved,
                scope,
                file,
                finding,
                &finding.resolved_at,
            ));
        }
        response_events(scope, file, finding, &mut events);
    }
    if let Some(comments) = &bucket.github_comments {
        github_reply_events(scope, &comments.comments, &mut events);
    }
    events
}

pub fn fold(
    buckets: impl IntoIterator<Item = (FeedbackScope, BucketSignals)>,
) -> Vec<FeedbackEvent> {
    let mut seen = HashSet::new();
    let mut events: Vec<FeedbackEvent> = buckets
        .into_iter()
        .flat_map(|(scope, bucket)| bucket_events(&scope, &bucket))
        .filter(|event| {
            seen.insert((
                event.scope.clone(),
                event.kind,
                event.subject.clone(),
                event.at.clone(),
            ))
        })
        .collect();
    events.sort_by(|a, b| {
        b.at.cmp(&a.at)
            .then_with(|| a.scope.cmp(&b.scope))
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| a.subject.cmp(&b.subject))
    });
    events.truncate(FEEDBACK_MAX_EVENTS);
    events
}

pub fn excerpt(text: &str) -> String {
    let mut out = String::new();
    for (count, word) in text.split_whitespace().enumerate() {
        if count > 0 {
            out.push(' ');
        }
        out.push_str(word);
        if out.chars().count() >= FEEDBACK_EXCERPT_MAX_CHARS {
            break;
        }
    }
    out.chars().take(FEEDBACK_EXCERPT_MAX_CHARS).collect()
}

fn disposition_events<'a>(
    scope: &FeedbackScope,
    held: &'a FindingDispositions,
    events: &mut Vec<FeedbackEvent>,
) -> BTreeSet<&'a str> {
    let mut fixed_ids = BTreeSet::new();
    for record in &held.dispositions {
        let kind = if record.kind == DispositionKind::Fixed {
            if !record.finding_id.is_empty() {
                fixed_ids.insert(record.finding_id.as_str());
            }
            FeedbackKind::Resolved
        } else {
            FeedbackKind::Dismissed
        };
        let repeat_key = if record.repeat_key.is_empty() {
            no_repeat_key(&record.file, &record.title)
        } else {
            record.repeat_key.clone()
        };
        events.push(FeedbackEvent {
            kind,
            scope: scope.clone(),
            subject: FeedbackSubject::Finding {
                id: if record.finding_id.is_empty() {
                    record.key.clone()
                } else {
                    record.finding_id.clone()
                },
            },
            repeat_key,
            file: record.file.clone(),
            excerpt: excerpt(&record.title),
            reason: record
                .reason
                .as_deref()
                .map(excerpt)
                .filter(|reason| !reason.is_empty()),
            disposition: Some(record.kind),
            author: None,
            at: record.recorded_at.clone(),
        });
    }
    fixed_ids
}

fn finding_event(
    kind: FeedbackKind,
    scope: &FeedbackScope,
    file: &str,
    finding: &Finding,
    at: &str,
) -> FeedbackEvent {
    FeedbackEvent {
        kind,
        scope: scope.clone(),
        subject: FeedbackSubject::Finding {
            id: finding.id.clone(),
        },
        repeat_key: no_repeat_key(file, &finding.title),
        file: file.to_string(),
        excerpt: excerpt(&finding.title),
        reason: None,
        disposition: None,
        author: None,
        at: at.to_string(),
    }
}

fn response_events(
    scope: &FeedbackScope,
    file: &str,
    finding: &Finding,
    events: &mut Vec<FeedbackEvent>,
) {
    for response in &finding.responses {
        let text = excerpt(&response.text);
        if text.is_empty() {
            continue;
        }
        events.push(FeedbackEvent {
            kind: FeedbackKind::ValidationReply,
            scope: scope.clone(),
            subject: FeedbackSubject::Response {
                finding_id: finding.id.clone(),
                response_id: response.id.clone(),
            },
            repeat_key: no_repeat_key(file, &finding.title),
            file: file.to_string(),
            excerpt: text,
            reason: None,
            disposition: None,
            author: None,
            at: response.timestamp.clone(),
        });
    }
}

fn github_reply_events(
    scope: &FeedbackScope,
    comments: &[GithubComment],
    events: &mut Vec<FeedbackEvent>,
) {
    let by_id: HashMap<&str, &GithubComment> = comments
        .iter()
        .map(|comment| (comment.id.as_str(), comment))
        .collect();
    for reply in comments {
        if reply.source != "github" || parse_marker(&reply.comment).is_some() {
            continue;
        }
        let Some(root) = thread_root(reply, &by_id) else {
            continue;
        };
        let Some(repeat_key) = parse_marker(&root.comment) else {
            continue;
        };
        let text = excerpt(&reply.comment);
        if text.is_empty() {
            continue;
        }
        events.push(FeedbackEvent {
            kind: FeedbackKind::GithubReply,
            scope: scope.clone(),
            subject: FeedbackSubject::Comment {
                id: reply.id.clone(),
            },
            repeat_key,
            file: root.file.clone(),
            excerpt: text,
            reason: None,
            disposition: None,
            author: Some(reply.author.clone()).filter(|author| !author.is_empty()),
            at: reply.timestamp.clone(),
        });
    }
}

fn thread_root<'a>(
    reply: &'a GithubComment,
    by_id: &HashMap<&str, &'a GithubComment>,
) -> Option<&'a GithubComment> {
    let mut current = by_id.get(reply.in_reply_to.as_deref()?).copied()?;
    for _ in 0..REPLY_CHAIN_MAX_DEPTH {
        let Some(parent) = current
            .in_reply_to
            .as_deref()
            .and_then(|id| by_id.get(id).copied())
        else {
            return Some(current);
        };
        current = parent;
    }
    None
}

#[cfg(test)]
mod tests;
