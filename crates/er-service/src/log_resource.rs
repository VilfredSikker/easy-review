use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use er_core::ai_state::AiState;
use er_core::comments::CommentRef;
use er_core::commit::full_sha;
use er_core::dispositions::{DispositionKind, FindingDisposition};
use er_core::file_rows::severity_str;
use er_core::identity::finding_key;
use er_core::log::{
    code_at_the_time, in_time_order, instant, status, Status, StatusFacts, StoredCode,
};
use er_core::place::Placement;
use er_core::review::Finding;
use er_protocol as wire;

use crate::content::TabContent;
use crate::tab_key::TabKey;

pub fn log_version(content: &TabContent) -> u64 {
    content
        .ai
        .revision
        .max(content.diff.revision)
        .max(content.pr.revision)
}

type Built = HashMap<TabKey, (u64, Arc<wire::Log>)>;

#[derive(Clone, Default)]
pub struct LogCache {
    held: Arc<Mutex<Built>>,
}

impl LogCache {
    pub fn log(
        &self,
        content: &TabContent,
        listed: impl FnOnce() -> HashSet<TabKey>,
    ) -> (u64, Arc<wire::Log>) {
        let version = log_version(content);
        let hit = self
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&content.key)
            .filter(|(held, _)| *held == version)
            .map(|(_, log)| Arc::clone(log));
        if let Some(log) = hit {
            return (version, log);
        }
        let log = Arc::new(log_resource(content));
        let kept = listed();
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.retain(|key, _| kept.contains(key));
        held.insert(content.key, (version, Arc::clone(&log)));
        (version, log)
    }
}

pub fn log_resource(content: &TabContent) -> wire::Log {
    let ai = &content.ai.state;
    let mut commits = commits(content);
    let mut replies = replies_by_root(ai);
    let mut items: Vec<wire::LogItem> = roots(ai)
        .map(|root| {
            thread_item(
                content,
                &root,
                replies.remove(root.id()).unwrap_or_default(),
            )
        })
        .collect();
    items.extend(finding_items(content));
    link_trailers(&mut items, &commits);
    settle_links(&mut items, &mut commits);
    items.extend(dismissed_items(ai));
    for item in &mut items {
        in_time_order(&mut item.events, |event| &event.at);
    }
    let mut entries: Vec<wire::LogEntry> = commits
        .into_iter()
        .map(|(commit, _)| wire::LogEntry::Commit(commit))
        .collect();
    entries.extend(items.into_iter().map(wire::LogEntry::Item));
    in_time_order(&mut entries, entry_at);
    wire::Log { entries }
}

fn entry_at(entry: &wire::LogEntry) -> &str {
    match entry {
        wire::LogEntry::Commit(commit) => &commit.at,
        wire::LogEntry::Item(item) if !item.at.is_empty() => &item.at,
        wire::LogEntry::Item(item) => item
            .events
            .iter()
            .map(|event| event.at.as_str())
            .find(|at| !at.is_empty())
            .unwrap_or(""),
    }
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

fn display_author(raw: &str, from_github: bool) -> String {
    if raw.is_empty() && !from_github {
        "You"
    } else {
        raw
    }
    .to_string()
}

fn comment_author(row: &er_core::annotations::GithubComment) -> String {
    display_author(&row.author, row.source == "github")
}

fn wire_status(status: Status) -> wire::LogStatus {
    match status {
        Status::Open => wire::LogStatus::Open,
        Status::ChangedSince => wire::LogStatus::ChangedSince,
        Status::Resolved => wire::LogStatus::Resolved,
        Status::Dismissed => wire::LogStatus::Dismissed,
        Status::Detached => wire::LogStatus::Detached,
    }
}

fn code_lines(code: &StoredCode<'_>) -> Vec<wire::CodeLine> {
    code_at_the_time(code)
        .into_iter()
        .map(|(text, own)| wire::CodeLine {
            text: text.to_string(),
            own,
        })
        .collect()
}

fn event(kind: wire::LogEventKind, at: &str) -> wire::LogEvent {
    wire::LogEvent {
        kind,
        at: at.to_string(),
        author: String::new(),
        body_markdown: String::new(),
        id: None,
        disposition: None,
        commit: None,
    }
}

fn linked(sha: String, at: &str) -> wire::LogEvent {
    wire::LogEvent {
        commit: Some(sha),
        ..event(wire::LogEventKind::LinkedCommit, at)
    }
}

fn reply(id: &str, author: String, at: &str, body: &str) -> wire::LogEvent {
    wire::LogEvent {
        author,
        body_markdown: body.to_string(),
        id: Some(id.to_string()),
        ..event(wire::LogEventKind::Reply, at)
    }
}

fn roots(ai: &AiState) -> impl Iterator<Item = CommentRef<'_>> {
    let questions = ai.questions.iter().flat_map(|q| &q.questions);
    let notes = ai.notes.iter().flat_map(|n| &n.notes);
    let comments = ai.github_comments.iter().flat_map(|c| &c.comments);
    questions
        .filter(|row| row.in_reply_to.is_none())
        .map(CommentRef::Question)
        .chain(
            notes
                .filter(|row| row.in_reply_to.is_none())
                .map(CommentRef::Note),
        )
        .chain(
            comments
                .filter(|row| row.in_reply_to.is_none())
                .map(CommentRef::GithubComment),
        )
}

fn replies_by_root(ai: &AiState) -> HashMap<&str, Vec<wire::LogEvent>> {
    let mut replies: HashMap<&str, Vec<wire::LogEvent>> = HashMap::new();
    let private = ai
        .questions
        .iter()
        .flat_map(|q| &q.questions)
        .chain(ai.notes.iter().flat_map(|n| &n.notes));
    for row in private {
        if let Some(root) = row.in_reply_to.as_deref() {
            replies.entry(root).or_default().push(reply(
                &row.id,
                display_author(&row.author, false),
                &row.timestamp,
                &row.text,
            ));
        }
    }
    for row in ai.github_comments.iter().flat_map(|c| &c.comments) {
        if let Some(root) = row.in_reply_to.as_deref() {
            replies.entry(root).or_default().push(reply(
                &row.id,
                comment_author(row),
                &row.timestamp,
                row.shown_text(),
            ));
        }
    }
    replies
}

struct ThreadRow<'a> {
    kind: wire::LogItemKind,
    side: &'a str,
    author: String,
    at: &'a str,
    body: &'a str,
    resolved: bool,
    resolved_at: &'a str,
    resolved_by_commit: Option<&'a str>,
    commit: Option<&'a String>,
    code: StoredCode<'a>,
}

fn thread_row<'a>(root: &CommentRef<'a>) -> ThreadRow<'a> {
    match *root {
        CommentRef::Question(row) | CommentRef::Note(row) => ThreadRow {
            kind: if matches!(root, CommentRef::Question(_)) {
                wire::LogItemKind::Question
            } else {
                wire::LogItemKind::Note
            },
            side: &row.side,
            author: display_author(&row.author, false),
            at: &row.timestamp,
            body: &row.text,
            resolved: row.resolved,
            resolved_at: row.resolved_at.as_deref().unwrap_or_default(),
            resolved_by_commit: row.resolved_by_commit.as_deref(),
            commit: row.commit.as_ref(),
            code: StoredCode {
                line_text: &row.line_text,
                context_before: &row.context_before,
                line_content: &row.line_content,
                context_after: &row.context_after,
            },
        },
        CommentRef::GithubComment(row) => ThreadRow {
            kind: wire::LogItemKind::Comment,
            side: &row.side,
            author: comment_author(row),
            at: &row.timestamp,
            body: row.shown_text(),
            resolved: row.resolved,
            resolved_at: "",
            resolved_by_commit: None,
            commit: row.commit.as_ref(),
            code: StoredCode {
                line_text: &row.line_text,
                context_before: &row.context_before,
                line_content: &row.line_content,
                context_after: &row.context_after,
            },
        },
    }
}

fn thread_item(
    content: &TabContent,
    root: &CommentRef<'_>,
    mut events: Vec<wire::LogEvent>,
) -> wire::LogItem {
    let ai = &content.ai.state;
    let row = thread_row(root);
    let detached = ai.comment_place(root).is_detached();
    let changed_since = crate::changed_since::comment_changed_since(content, root);
    if changed_since {
        events.push(event(wire::LogEventKind::LinesChanged, ""));
    }
    if row.resolved {
        events.push(event(wire::LogEventKind::Resolved, row.resolved_at));
        if let Some(sha) = row.resolved_by_commit.and_then(full_sha) {
            events.push(linked(sha, row.resolved_at));
        }
    }
    let at = ai.comment_placed(root).unwrap_or(Placement {
        hunk_index: root.hunk_index(),
        line_start: root.line_start(),
        line_end: root.line_end(),
    });
    wire::LogItem {
        id: root.id().to_string(),
        kind: row.kind,
        file: root.file().to_string(),
        line: at.line_start.map(count),
        line_end: at.line_end.map(count),
        side: row.side.to_string(),
        author: row.author,
        at: row.at.to_string(),
        title: String::new(),
        body_markdown: row.body.to_string(),
        severity: None,
        status: wire_status(status(StatusFacts {
            resolved: row.resolved,
            dismissed: false,
            detached,
            changed_since,
        })),
        commit: row.commit.cloned(),
        code_at_the_time: code_lines(&row.code),
        events,
    }
}

fn finding_items(content: &TabContent) -> Vec<wire::LogItem> {
    let ai = &content.ai.state;
    let created_at = ai.review.as_ref().map_or("", |r| r.created_at.as_str());
    let (active, resolved, _) = crate::annotations_resource::projected_findings(ai);
    active
        .into_iter()
        .chain(resolved)
        .map(|(path, finding)| finding_item(ai, created_at, path, finding))
        .collect()
}

fn identity(path: &str, finding: &Finding) -> String {
    finding_key(path, finding.line_start, finding.hunk_index, &finding.title)
}

fn recorded(record: &FindingDisposition) -> (Option<i64>, &str) {
    (instant(&record.recorded_at), &record.recorded_at)
}

fn fixed_record<'a>(
    ai: &'a AiState,
    path: &str,
    finding: &Finding,
) -> Option<&'a FindingDisposition> {
    let key = identity(path, finding);
    ai.dispositions
        .iter()
        .flat_map(|held| &held.dispositions)
        .filter(|record| record.kind == DispositionKind::Fixed && record.key == key)
        .max_by(|a, b| recorded(a).cmp(&recorded(b)))
}

fn finding_item(ai: &AiState, created_at: &str, path: &str, finding: &Finding) -> wire::LogItem {
    let mut events: Vec<wire::LogEvent> = finding
        .responses
        .iter()
        .map(|response| {
            reply(
                &response.id,
                "AI".to_string(),
                &response.timestamp,
                &response.text,
            )
        })
        .collect();
    if finding.resolved {
        let fixed = fixed_record(ai, path, finding);
        let at = if finding.resolved_at.is_empty() {
            fixed.map_or("", |record| record.recorded_at.as_str())
        } else {
            finding.resolved_at.as_str()
        };
        let note = if finding.resolved_note.is_empty() {
            fixed
                .and_then(|record| record.reason.as_deref())
                .unwrap_or("")
        } else {
            finding.resolved_note.as_str()
        };
        events.push(wire::LogEvent {
            body_markdown: note.to_string(),
            disposition: fixed.map(|_| "fixed".to_string()),
            ..event(wire::LogEventKind::Resolved, at)
        });
    }
    let at = finding.placed();
    wire::LogItem {
        id: finding.id.clone(),
        kind: wire::LogItemKind::Finding,
        file: path.to_string(),
        line: at.and_then(|at| at.line_start).map(count),
        line_end: at.and_then(|at| at.line_end).map(count),
        side: String::new(),
        author: "AI".to_string(),
        at: created_at.to_string(),
        title: finding.title.clone(),
        body_markdown: finding.description.clone(),
        severity: Some(severity_str(finding.severity).to_string()),
        status: wire_status(status(StatusFacts {
            resolved: finding.resolved,
            dismissed: false,
            detached: finding.place.is_detached(),
            changed_since: false,
        })),
        commit: None,
        code_at_the_time: code_lines(&StoredCode {
            line_text: &[],
            context_before: &finding.context_before,
            line_content: &finding.line_content,
            context_after: &finding.context_after,
        }),
        events,
    }
}

const fn disposition_name(kind: DispositionKind) -> &'static str {
    match kind {
        DispositionKind::Fixed => "fixed",
        DispositionKind::Wrong => "wrong",
        DispositionKind::Intentional => "intentional",
        DispositionKind::DoesNotMatter => "does_not_matter",
    }
}

fn dismissed_items(ai: &AiState) -> Vec<wire::LogItem> {
    let (active, resolved, _) = crate::annotations_resource::projected_findings(ai);
    let present: HashSet<String> = active
        .into_iter()
        .chain(resolved)
        .map(|(path, finding)| identity(path, finding))
        .collect();
    let mut newest: HashMap<&str, &FindingDisposition> = HashMap::new();
    for record in ai.dispositions.iter().flat_map(|held| &held.dispositions) {
        if record.kind.keeps_finding() || present.contains(&record.key) {
            continue;
        }
        let slot = newest.entry(record.key.as_str()).or_insert(record);
        if recorded(record) >= recorded(slot) {
            *slot = record;
        }
    }
    let mut records: Vec<_> = newest.into_iter().collect();
    records.sort_by(|a, b| a.0.cmp(b.0));
    records
        .into_iter()
        .map(|(key, record)| dismissed_item(key, record))
        .collect()
}

fn dismissed_item(key: &str, record: &FindingDisposition) -> wire::LogItem {
    let dismissal = wire::LogEvent {
        body_markdown: record.reason.clone().unwrap_or_default(),
        disposition: Some(disposition_name(record.kind).to_string()),
        ..event(wire::LogEventKind::Dismissed, &record.recorded_at)
    };
    wire::LogItem {
        id: format!("dismissed:{key}"),
        kind: wire::LogItemKind::Finding,
        file: record.file.clone(),
        line: record.line_start.map(count),
        line_end: None,
        side: String::new(),
        author: "AI".to_string(),
        at: String::new(),
        title: record.title.clone(),
        body_markdown: String::new(),
        severity: Some(severity_str(record.severity).to_string()),
        status: wire_status(status(StatusFacts {
            dismissed: true,
            ..StatusFacts::default()
        })),
        commit: None,
        code_at_the_time: Vec::new(),
        events: vec![dismissal],
    }
}

type TabCommit = (wire::LogCommit, Vec<String>);

fn link_trailers(items: &mut [wire::LogItem], commits: &[TabCommit]) {
    let mut by_id: HashMap<String, Vec<usize>> = HashMap::new();
    for (at, item) in items.iter().enumerate() {
        by_id.entry(item.id.clone()).or_default().push(at);
    }
    for (commit, ids) in commits {
        for id in ids {
            let Some(&[at]) = by_id.get(id).map(Vec::as_slice) else {
                continue;
            };
            let item = &mut items[at];
            if item.kind == wire::LogItemKind::Finding && !made_after(&commit.at, &item.at) {
                continue;
            }
            item.events
                .push(linked(commit.sha.to_ascii_lowercase(), &commit.at));
        }
    }
}

fn made_after(commit_at: &str, item_at: &str) -> bool {
    matches!((instant(commit_at), instant(item_at)), (Some(commit), Some(item)) if commit >= item)
}

fn settle_links(items: &mut [wire::LogItem], commits: &mut [TabCommit]) {
    for item in items {
        let mut seen: HashSet<String> = HashSet::new();
        item.events.retain_mut(|event| {
            let Some(sha) = event.commit.clone() else {
                return true;
            };
            if !seen.insert(sha.clone()) {
                return false;
            }
            if let Some((commit, _)) = commits
                .iter_mut()
                .find(|(commit, _)| commit.sha.eq_ignore_ascii_case(&sha))
            {
                event.at.clone_from(&commit.at);
                if !commit.items.contains(&item.id) {
                    commit.items.push(item.id.clone());
                }
            }
            true
        });
    }
}

fn commits(content: &TabContent) -> Vec<TabCommit> {
    if !content.pr.commits.is_empty() {
        return content
            .pr
            .commits
            .iter()
            .map(|commit| {
                (
                    wire::LogCommit {
                        sha: commit.hash.clone(),
                        short_sha: commit.short_hash.clone(),
                        subject: commit.subject.clone(),
                        author: commit.author.clone(),
                        at: commit.date.clone(),
                        items: Vec::new(),
                    },
                    commit.er_items.clone(),
                )
            })
            .collect();
    }
    content
        .diff
        .meta
        .commits
        .iter()
        .map(|commit| {
            (
                wire::LogCommit {
                    sha: commit.sha.clone(),
                    short_sha: commit.sha.chars().take(7).collect(),
                    subject: commit.title.clone(),
                    author: commit.author.clone(),
                    at: commit.committed_at.clone(),
                    items: Vec::new(),
                },
                commit.er_items.clone(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod link_tests;
