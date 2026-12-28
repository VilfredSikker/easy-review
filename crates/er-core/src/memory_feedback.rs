use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};

use crate::accepted_findings::AcceptedFindings;
use crate::annotations::{ErGithubComments, GithubComment};
use crate::clock::parse_rfc3339_secs;
use crate::dispositions::{DispositionKind, FindingDisposition, FindingDispositions};
use crate::github_feedback::{attribute, Attribution, Author, Authors, Vote};
use crate::identity::{finding_key, no_repeat_key};
use crate::pr_bot_post::{comment_title, parse_marker, FindingMarker};
use crate::review::Finding;

pub const FEEDBACK_EXCERPT_MAX_CHARS: usize = 280;
pub const FEEDBACK_FIELD_MAX_CHARS: usize = 512;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    Local,
    GithubUnverified,
    GithubTrusted,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FeedbackScope {
    Pr { number: u64 },
    Branch { branch_slug: String, bucket: String },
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
pub struct DispositionFacts {
    pub kind: DispositionKind,
    pub key: String,
    pub diff_hash: String,
    pub lens: String,
    pub category: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedbackEvent {
    pub kind: FeedbackKind,
    pub trust: Trust,
    pub scope: FeedbackScope,
    pub subject: FeedbackSubject,
    pub repeat_key: String,
    pub file: String,
    pub excerpt: String,
    pub reason: Option<String>,
    pub disposition: Option<DispositionFacts>,
    pub author: Option<String>,
    pub root_author: Option<String>,
    pub at: String,
}

impl FeedbackEvent {
    fn local(
        kind: FeedbackKind,
        scope: &FeedbackScope,
        subject: FeedbackSubject,
        file: &str,
        repeat_key: &str,
    ) -> Self {
        Self {
            kind,
            trust: Trust::Local,
            scope: scope.clone(),
            subject,
            repeat_key: capped(repeat_key),
            file: capped(file),
            excerpt: String::new(),
            reason: None,
            disposition: None,
            author: None,
            root_author: None,
            at: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BucketSignals {
    pub dispositions: Option<FindingDispositions>,
    pub accepted: Option<AcceptedFindings>,
    pub findings: Vec<(String, Finding)>,
    pub github_comments: Option<ErGithubComments>,
    pub projected_keys: HashMap<String, String>,
    pub authors: Authors,
}

#[derive(Default)]
struct FixedRecords<'a> {
    ids: BTreeSet<&'a str>,
    keys: BTreeSet<&'a str>,
}

pub fn bucket_events(scope: &FeedbackScope, bucket: &BucketSignals) -> Vec<FeedbackEvent> {
    let mut events = Vec::new();
    let fixed = bucket
        .dispositions
        .as_ref()
        .map(|held| disposition_events(scope, held, &mut events))
        .unwrap_or_default();
    let accepted_rows = bucket
        .accepted
        .iter()
        .flat_map(|accepted| &accepted.findings);
    for row in accepted_rows.clone() {
        let mut event = finding_event(FeedbackKind::Accepted, scope, &row.file, &row.finding);
        event.at = capped(&row.accepted_at);
        events.push(event);
    }
    let reviewed = bucket
        .findings
        .iter()
        .map(|(file, finding)| (file.as_str(), finding));
    let accepted = accepted_rows.map(|row| (row.file.as_str(), &row.finding));
    let mut resolved_ids = HashSet::new();
    for (file, finding) in reviewed.chain(accepted) {
        if finding.resolved
            && !fixed.covers(file, finding, &bucket.projected_keys)
            && resolved_ids.insert(finding.id.as_str())
        {
            let mut event = finding_event(FeedbackKind::Resolved, scope, file, finding);
            event.at = capped(&finding.resolved_at);
            events.push(event);
        }
        response_events(scope, file, finding, &mut events);
    }
    if let Some(comments) = &bucket.github_comments {
        github_reply_events(scope, &comments.comments, &bucket.authors, &mut events);
        viewer_vote_events(scope, &comments.comments, &bucket.authors, &mut events);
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
        newest_first(&a.at, &b.at)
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

fn capped(text: &str) -> String {
    text.chars().take(FEEDBACK_FIELD_MAX_CHARS).collect()
}

fn newest_first(a: &str, b: &str) -> Ordering {
    match (time_rank(a), time_rank(b)) {
        ((2, _), (2, _)) => Ordering::Equal,
        ((rank_a, Some(secs_a)), (rank_b, Some(secs_b))) if rank_a == rank_b => secs_b.cmp(&secs_a),
        ((rank_a, _), (rank_b, _)) if rank_a == rank_b => b.cmp(a),
        ((rank_a, _), (rank_b, _)) => rank_a.cmp(&rank_b),
    }
}

fn time_rank(at: &str) -> (u8, Option<i64>) {
    if at.trim().is_empty() {
        return (2, None);
    }
    match parse_rfc3339_secs(at) {
        Some(secs) => (0, Some(secs)),
        None => (1, None),
    }
}

impl FixedRecords<'_> {
    fn covers(&self, file: &str, finding: &Finding, projected: &HashMap<String, String>) -> bool {
        if self.ids.contains(finding.id.as_str()) {
            return true;
        }
        let raw = finding_key(file, finding.line_start, finding.hunk_index, &finding.title);
        self.keys.contains(raw.as_str())
            || projected
                .get(&finding.id)
                .is_some_and(|key| self.keys.contains(key.as_str()))
    }
}

fn disposition_events<'a>(
    scope: &FeedbackScope,
    held: &'a FindingDispositions,
    events: &mut Vec<FeedbackEvent>,
) -> FixedRecords<'a> {
    let mut fixed = FixedRecords::default();
    for record in &held.dispositions {
        let kind = if record.kind == DispositionKind::Fixed {
            if !record.finding_id.is_empty() {
                fixed.ids.insert(record.finding_id.as_str());
            }
            if !record.key.is_empty() {
                fixed.keys.insert(record.key.as_str());
            }
            FeedbackKind::Resolved
        } else {
            FeedbackKind::Dismissed
        };
        events.push(disposition_event(kind, scope, record));
    }
    fixed
}

fn disposition_event(
    kind: FeedbackKind,
    scope: &FeedbackScope,
    record: &FindingDisposition,
) -> FeedbackEvent {
    let repeat_key = if record.repeat_key.is_empty() {
        no_repeat_key(&record.file, &record.title)
    } else {
        record.repeat_key.clone()
    };
    let id = if record.finding_id.is_empty() {
        &record.key
    } else {
        &record.finding_id
    };
    let subject = FeedbackSubject::Finding { id: capped(id) };
    let mut event = FeedbackEvent::local(kind, scope, subject, &record.file, &repeat_key);
    event.excerpt = excerpt(&record.title);
    event.reason = record
        .reason
        .as_deref()
        .map(excerpt)
        .filter(|reason| !reason.is_empty());
    event.disposition = Some(DispositionFacts {
        kind: record.kind,
        key: capped(&record.key),
        diff_hash: capped(&record.diff_hash),
        lens: capped(&record.lens),
        category: capped(&record.category),
    });
    event.at = capped(&record.recorded_at);
    event
}

fn finding_event(
    kind: FeedbackKind,
    scope: &FeedbackScope,
    file: &str,
    finding: &Finding,
) -> FeedbackEvent {
    let subject = FeedbackSubject::Finding {
        id: capped(&finding.id),
    };
    let repeat_key = no_repeat_key(file, &finding.title);
    let mut event = FeedbackEvent::local(kind, scope, subject, file, &repeat_key);
    event.excerpt = excerpt(&finding.title);
    event
}

fn response_events(
    scope: &FeedbackScope,
    file: &str,
    finding: &Finding,
    events: &mut Vec<FeedbackEvent>,
) {
    let repeat_key = no_repeat_key(file, &finding.title);
    for response in &finding.responses {
        let text = excerpt(&response.text);
        if text.is_empty() {
            continue;
        }
        let subject = FeedbackSubject::Response {
            finding_id: capped(&finding.id),
            response_id: capped(&response.id),
        };
        let mut event = FeedbackEvent::local(
            FeedbackKind::ValidationReply,
            scope,
            subject,
            file,
            &repeat_key,
        );
        event.excerpt = text;
        event.at = capped(&response.timestamp);
        events.push(event);
    }
}

pub const VIEWER_VOTE_KEY_PREFIX: &str = "gh-vote:";

fn er_marker(comment: &GithubComment, authors: &Authors) -> Option<FindingMarker> {
    match attribute(&Author::named(&comment.author), &comment.comment, authors) {
        Attribution::ErFinding(marker) => Some(marker),
        Attribution::OtherBot | Attribution::Human => None,
    }
}

pub fn viewer_down_roots<'a>(
    comments: &'a [GithubComment],
    authors: &'a Authors,
) -> impl Iterator<Item = (&'a GithubComment, FindingMarker)> {
    comments
        .iter()
        .filter(|root| {
            root.source == "github"
                && root.in_reply_to.is_none()
                && root.viewer_vote == Some(Vote::Down)
        })
        .filter_map(|root| Some((root, er_marker(root, authors)?)))
}

fn viewer_vote_events(
    scope: &FeedbackScope,
    comments: &[GithubComment],
    authors: &Authors,
    events: &mut Vec<FeedbackEvent>,
) {
    for (root, marker) in viewer_down_roots(comments, authors) {
        let subject = FeedbackSubject::Comment {
            id: capped(&root.id),
        };
        let mut event = FeedbackEvent::local(
            FeedbackKind::Dismissed,
            scope,
            subject,
            &root.file,
            &marker.key,
        );
        event.excerpt = excerpt(&comment_title(&root.comment));
        event.disposition = Some(DispositionFacts {
            kind: DispositionKind::DoesNotMatter,
            key: capped(&format!("{VIEWER_VOTE_KEY_PREFIX}{}", root.id)),
            diff_hash: String::new(),
            lens: capped(marker.lens.as_deref().unwrap_or_default()),
            category: capped(marker.category.as_deref().unwrap_or_default()),
        });
        event.at = capped(&root.timestamp);
        events.push(event);
    }
}

fn github_reply_events(
    scope: &FeedbackScope,
    comments: &[GithubComment],
    authors: &Authors,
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
        let Some(FindingMarker {
            key: repeat_key, ..
        }) = er_marker(root, authors)
        else {
            continue;
        };
        let text = excerpt(&reply.comment);
        if text.is_empty() {
            continue;
        }
        let subject = FeedbackSubject::Comment {
            id: capped(&reply.id),
        };
        let mut event = FeedbackEvent::local(
            FeedbackKind::GithubReply,
            scope,
            subject,
            &root.file,
            &repeat_key,
        );
        event.trust = Trust::GithubUnverified;
        event.excerpt = text;
        event.author = named(&reply.author);
        event.root_author = named(&root.author);
        event.at = capped(&reply.timestamp);
        events.push(event);
    }
}

fn named(author: &str) -> Option<String> {
    (!author.is_empty()).then(|| capped(author))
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
