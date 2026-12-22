use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use er_core::annotations::{ErNotes, ErQuestions, PrivateAnnotation};
use er_core::annotations::{LineAnchor, WrittenPayload};
use er_core::clock::now_rfc3339;
use er_core::hash::compute_diff_hash;
use er_core::review::{Finding, RiskLevel};
use er_store::kinds::annotation_store;
use er_store::kinds::finding_responses::append_finding_response;
use er_store::kinds::loader::load_ai_state;

use super::agent_text;
use super::item_commit::BranchCommit;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrFindingItem {
    pub id: String,
    pub file: String,
    pub severity: String,
    pub category: String,
    pub title: String,
    pub description: String,
    pub suggestion: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub improved_code: Option<String>,
    pub hunk_index: Option<usize>,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
    pub confidence: String,
    pub resolved: bool,
    pub outside_diff: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pre_existing: bool,
    pub responses: Vec<er_core::review::AiResponse>,
    /// `review`, `professor`, or `expert:<id>`.
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrReviewFeedback {
    pub owner: String,
    pub repo: String,
    pub number: u64,
    pub bucket_path: String,
    pub diff_hash: String,
    pub questions: Vec<PrivateAnnotation>,
    pub notes: Vec<PrivateAnnotation>,
    pub findings: Vec<PrFindingItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrFeedbackReply {
    pub id: String,
    pub kind: String,
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrFeedbackResolve {
    pub id: String,
    pub kind: String,
    /// True when the thread was already resolved and nothing was written.
    pub already_resolved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_by_commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[cfg(test)]
fn resolve_pr_er_dir(owner: &str, repo: &str, pr: u64) -> Result<String> {
    let slug = er_core::slug::repo_storage_slug(owner, repo);
    let er_dir = er_store::layout::resolve_managed_root_for_pr_bucket(&slug, pr).er_dir();
    if er_dir.is_empty() {
        bail!("failed to resolve managed PR storage for {owner}/{repo}#{pr}");
    }
    Ok(er_dir)
}

fn review_bucket_path(er_dir: &str) -> String {
    er_dir.to_string()
}

pub(crate) fn pr_diff_hash(er_dir: &str) -> String {
    let diff_tmp = Path::new(er_dir).join("diff-tmp");
    if let Ok(content) = std::fs::read_to_string(&diff_tmp) {
        if !content.trim().is_empty() {
            return compute_diff_hash(&content);
        }
    }
    if let Some(review) = er_store::layout::read_found::<er_core::review::ErReview>(er_dir, ()) {
        if !review.diff_hash.is_empty() {
            return review.diff_hash;
        }
    }
    let Ok((store, scope)) = store_for(er_dir) else {
        return String::new();
    };
    if let Ok(er_store::Loaded::Found(stored)) =
        er_store::kinds::annotation_store::load_questions(&store, &scope)
    {
        if !stored.value.diff_hash.is_empty() {
            return stored.value.diff_hash;
        }
    }
    if let Ok(er_store::Loaded::Found(stored)) =
        er_store::kinds::annotation_store::load_notes(&store, &scope)
    {
        if !stored.value.diff_hash.is_empty() {
            return stored.value.diff_hash;
        }
    }
    String::new()
}

const fn severity_label(level: RiskLevel) -> &'static str {
    match level {
        RiskLevel::High => "high",
        RiskLevel::Medium => "medium",
        RiskLevel::Low => "low",
        RiskLevel::Info => "info",
    }
}

/// Which producer raised a finding, as a stable label for the exported item:
/// `professor`, `expert:<id>`, or `review` for the general pass.
///
/// Reads the finding's `lens`. `category` holds a defect kind, not the
/// producer, so it is the wrong field for this.
fn finding_source(lens: &str) -> String {
    if lens == er_core::professor::PROFESSOR_ID {
        "professor".to_string()
    } else if lens.starts_with("expert:") {
        lens.to_string()
    } else if er_core::experts::expert_by_id(lens).is_some() {
        format!("expert:{lens}")
    } else {
        "review".to_string()
    }
}

fn collect_findings(review: &er_core::review::ErReview) -> Vec<PrFindingItem> {
    let mut out = Vec::new();
    for (file, fr) in &review.files {
        for f in &fr.findings {
            out.push(finding_to_item(file, f));
        }
    }
    out.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then_with(|| a.line_start.cmp(&b.line_start))
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

fn finding_to_item(file: &str, f: &Finding) -> PrFindingItem {
    let (line_start, line_end) = f.current_lines();
    PrFindingItem {
        id: f.id.clone(),
        file: file.to_string(),
        severity: severity_label(f.severity).to_string(),
        category: f.category.clone(),
        title: f.title.clone(),
        description: f.description.clone(),
        suggestion: f.suggestion.clone(),
        existing_code: f.existing_code.clone(),
        improved_code: f.improved_code.clone(),
        hunk_index: f.current_hunk(),
        line_start,
        line_end,
        confidence: format!("{:?}", f.confidence).to_ascii_lowercase(),
        resolved: f.resolved,
        outside_diff: f.outside_diff,
        pre_existing: f.pre_existing,
        responses: f.responses.clone(),
        source: finding_source(&f.lens),
    }
}

fn store_for(er_dir: &str) -> Result<(er_store::ArtifactStore, er_store::Scope)> {
    Ok((er_store::layout::store(), er_store::Scope::dir(er_dir)?))
}

fn load_questions(er_dir: &str) -> Result<ErQuestions> {
    let (store, scope) = store_for(er_dir)?;
    match er_store::kinds::annotation_store::load_questions(&store, &scope)? {
        er_store::Loaded::Found(stored) => Ok(stored.value),
        er_store::Loaded::Absent => Ok(ErQuestions {
            version: 1,
            diff_hash: String::new(),
            questions: Vec::new(),
        }),
        er_store::Loaded::Unreadable(reason) => {
            let path = er_store::kinds::annotation_store::path_of::<ErQuestions>(&store, &scope)?;
            bail!("parse corrupt annotation at {}: {reason:?}", path.display())
        }
    }
}

fn load_notes(er_dir: &str) -> Result<ErNotes> {
    let (store, scope) = store_for(er_dir)?;
    match er_store::kinds::annotation_store::load_notes(&store, &scope)? {
        er_store::Loaded::Found(stored) => Ok(stored.value),
        er_store::Loaded::Absent => Ok(ErNotes {
            version: 1,
            diff_hash: String::new(),
            notes: Vec::new(),
        }),
        er_store::Loaded::Unreadable(reason) => {
            let path = er_store::kinds::annotation_store::path_of::<ErNotes>(&store, &scope)?;
            bail!("parse corrupt annotation at {}: {reason:?}", path.display())
        }
    }
}

fn validate_parent_thread<'a>(
    items: &'a [PrivateAnnotation],
    parent_id: &str,
    kind: &str,
) -> Result<&'a PrivateAnnotation> {
    let parent = items
        .iter()
        .find(|q| q.id == parent_id)
        .with_context(|| format!("{kind} not found: {parent_id}"))?;
    if parent.in_reply_to.is_some() {
        bail!("reply to the top-level {kind} id, not a reply (flat threads)");
    }
    Ok(parent)
}

/// Resolve sets `resolved` on the root only, so a reply under a resolved root
/// is dropped by its parent rather than by its own flag.
fn open_threads(items: Vec<PrivateAnnotation>, include_resolved: bool) -> Vec<PrivateAnnotation> {
    if include_resolved {
        return items;
    }
    let resolved_roots: std::collections::HashSet<String> = items
        .iter()
        .filter(|q| q.resolved && q.in_reply_to.is_none())
        .map(|q| q.id.clone())
        .collect();
    items
        .into_iter()
        .filter(|q| {
            !q.resolved
                && !q
                    .in_reply_to
                    .as_deref()
                    .is_some_and(|parent| resolved_roots.contains(parent))
        })
        .collect()
}

pub fn get_review_feedback_in_dir(
    owner: &str,
    repo: &str,
    number: u64,
    er_dir: &str,
    branch_scope: Option<&str>,
    include_resolved: bool,
) -> Result<PrReviewFeedback> {
    let diff_hash = pr_diff_hash(er_dir);
    let ai = load_ai_state(er_dir, &diff_hash, branch_scope);

    let questions = open_threads(
        ai.questions.map(|qs| qs.questions).unwrap_or_default(),
        include_resolved,
    );
    let notes = open_threads(
        ai.notes.map(|ns| ns.notes).unwrap_or_default(),
        include_resolved,
    );

    let findings = ai
        .review
        .as_ref()
        .map(collect_findings)
        .unwrap_or_default()
        .into_iter()
        .filter(|f| include_resolved || !f.resolved)
        .collect();

    Ok(PrReviewFeedback {
        owner: owner.to_string(),
        repo: repo.to_string(),
        number,
        bucket_path: review_bucket_path(er_dir),
        diff_hash,
        questions,
        notes,
        findings,
    })
}

pub fn reply_to_question_in_dir(
    er_dir: &str,
    question_id: &str,
    text: &str,
    author: Option<&str>,
) -> Result<PrFeedbackReply> {
    let text = agent_text::reply_text(text)?;
    let author = agent_text::author(author)?;
    let questions = load_questions(er_dir)?;
    let parent = validate_parent_thread(&questions.questions, question_id, "question")?;
    let id = mcp_reply(er_dir, ThreadKind::Question, &parent.id, &text, &author)?;
    Ok(PrFeedbackReply {
        id,
        kind: "question".to_string(),
        parent_id: Some(question_id.to_string()),
    })
}

pub fn reply_to_note_in_dir(
    er_dir: &str,
    note_id: &str,
    text: &str,
    author: Option<&str>,
) -> Result<PrFeedbackReply> {
    let text = agent_text::reply_text(text)?;
    let author = agent_text::author(author)?;
    let notes = load_notes(er_dir)?;
    let parent = validate_parent_thread(&notes.notes, note_id, "note")?;
    let id = mcp_reply(er_dir, ThreadKind::Note, &parent.id, &text, &author)?;
    Ok(PrFeedbackReply {
        id,
        kind: "note".to_string(),
        parent_id: Some(note_id.to_string()),
    })
}

pub fn reply_to_finding_in_dir(
    er_dir: &str,
    finding_id: &str,
    text: &str,
) -> Result<PrFeedbackReply> {
    let text = agent_text::reply_text(text)?;
    let id = append_finding_response(er_dir, finding_id, &text)?;
    Ok(PrFeedbackReply {
        id,
        kind: "finding".to_string(),
        parent_id: Some(finding_id.to_string()),
    })
}

/// MCP's reply: copied from the parent row, no diff fetched.
fn mcp_reply(
    er_dir: &str,
    kind: ThreadKind,
    parent_id: &str,
    text: &str,
    author: &str,
) -> Result<String> {
    let id = er_core::annotations::new_annotation_id(kind.prefix());
    write_thread_reply(ThreadReply {
        er_dir,
        kind,
        parent_id,
        id: id.clone(),
        text,
        author,
        diff_hash: &pr_diff_hash(er_dir),
        anchor: ReplyAnchor::FromParent,
    })?;
    Ok(id)
}

/// MCP's resolve: roots only, and a missing thread is an error.
pub fn resolve_item_in_dir(
    er_dir: &str,
    kind: ThreadKind,
    id: &str,
    commit: Option<&BranchCommit>,
) -> Result<PrFeedbackResolve> {
    let label = kind.label();
    match resolve_thread_row(er_dir, kind, id, true, commit)? {
        ResolveOutcome::NotFound => bail!("{label} not found: {id}"),
        ResolveOutcome::Unreadable(message) => bail!(message),
        ResolveOutcome::Resolved {
            already_resolved, ..
        } => Ok(PrFeedbackResolve {
            id: id.to_string(),
            kind: label.to_string(),
            already_resolved,
            resolved_by_commit: commit
                .filter(|_| !already_resolved)
                .map(|commit| commit.sha().to_string()),
            note: commit.filter(|_| already_resolved).map(|commit| {
                format!(
                    "the {label} was already resolved, so commit {} was not recorded",
                    commit.sha()
                )
            }),
        }),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadKind {
    Question,
    Note,
}

impl ThreadKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Question => "question",
            Self::Note => "note",
        }
    }

    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Question => "q-",
            Self::Note => "n-",
        }
    }
}

pub struct ReplyPlace {
    pub file: String,
    pub hunk_index: Option<usize>,
    pub anchor: LineAnchor,
    pub line_end: Option<usize>,
    pub side: String,
    pub anchor_status: String,
    pub relocated_at_hash: String,
    pub finding_ref: Option<String>,
    pub ai_action: Option<String>,
}

impl ReplyPlace {
    fn of(parent: &PrivateAnnotation) -> Self {
        Self {
            file: parent.file.clone(),
            hunk_index: parent.hunk_index,
            anchor: LineAnchor {
                line_start: parent.line_start,
                line_content: parent.line_content.clone(),
                line_text: Vec::new(),
                context_before: parent.context_before.clone(),
                context_after: parent.context_after.clone(),
                old_line_start: parent.old_line_start,
                hunk_header: parent.hunk_header.clone(),
            },
            line_end: parent.line_end,
            side: parent.side.clone(),
            anchor_status: parent.anchor_status.clone(),
            relocated_at_hash: parent.relocated_at_hash.clone(),
            finding_ref: parent.finding_ref.clone(),
            ai_action: None,
        }
    }
}

/// Where a reply takes its place from (ADR 0075). Each caller keeps the rows
/// it wrote before the two writers became one.
pub enum ReplyAnchor {
    /// Copy the parent row, which must still be in the file. MCP fetches no
    /// diff, so this is all it knows.
    FromParent,
    /// A place the workspace effect resolved against the diff it fetched. A
    /// missing file is started, and its diff hash is always replaced.
    Resolved(Box<ReplyPlace>),
}

pub struct ThreadReply<'a> {
    pub er_dir: &'a str,
    pub kind: ThreadKind,
    pub parent_id: &'a str,
    pub id: String,
    pub text: &'a str,
    pub author: &'a str,
    pub diff_hash: &'a str,
    pub anchor: ReplyAnchor,
}

fn reply_row(reply: &ThreadReply<'_>, rows: &[PrivateAnnotation]) -> Result<PrivateAnnotation> {
    let copied;
    let place = match &reply.anchor {
        ReplyAnchor::Resolved(place) => place,
        ReplyAnchor::FromParent => {
            let parent = rows
                .iter()
                .find(|row| row.id == reply.parent_id)
                .with_context(|| {
                    format!("{} not found: {}", reply.kind.label(), reply.parent_id)
                })?;
            copied = ReplyPlace::of(parent);
            &copied
        }
    };
    Ok(PrivateAnnotation {
        id: reply.id.clone(),
        timestamp: now_rfc3339(),
        file: place.file.clone(),
        hunk_index: place.hunk_index,
        line_start: place.anchor.line_start,
        line_end: place.line_end,
        line_content: place.anchor.line_content.clone(),
        commit: None,
        line_text: Vec::new(),
        text: reply.text.to_string(),
        resolved: false,
        resolved_at: None,
        resolved_by_commit: None,
        stale: false,
        context_before: place.anchor.context_before.clone(),
        context_after: place.anchor.context_after.clone(),
        old_line_start: place.anchor.old_line_start,
        side: place.side.clone(),
        hunk_header: place.anchor.hunk_header.clone(),
        anchor_status: place.anchor_status.clone(),
        relocated_at_hash: place.relocated_at_hash.clone(),
        in_reply_to: Some(reply.parent_id.to_string()),
        author: reply.author.to_string(),
        promoted_to: None,
        finding_ref: place.finding_ref.clone(),
        ai_action: place.ai_action.clone(),
        blob_id: None,
    })
}

/// The file's diff hash after a reply: always the reply's for a resolved
/// place; for a copied one, only when the reply has one or the file has none.
fn stored_diff_hash(current: &mut String, reply: &ThreadReply<'_>) {
    let replace = match reply.anchor {
        ReplyAnchor::Resolved(_) => true,
        ReplyAnchor::FromParent => current.is_empty() || !reply.diff_hash.is_empty(),
    };
    if replace {
        *current = reply.diff_hash.to_string();
    }
}

/// The one writer of question and note replies, for MCP and the workspace
/// effects alike. Returns the stored file.
pub(crate) fn write_thread_reply(reply: ThreadReply<'_>) -> Result<WrittenPayload> {
    let (store, scope) = store_for(reply.er_dir)?;
    let starts = matches!(reply.anchor, ReplyAnchor::Resolved(_));
    match reply.kind {
        ThreadKind::Question => {
            let path = annotation_store::path_of::<ErQuestions>(&store, &scope)?;
            let missing = format!("{} is missing or unreadable", path.display());
            let updated = annotation_store::update_questions(&store, &scope, |current| {
                let mut file = match current {
                    Some(file) => file,
                    None if starts => ErQuestions {
                        version: 1,
                        diff_hash: String::new(),
                        questions: Vec::new(),
                    },
                    None => bail!(missing),
                };
                let row = reply_row(&reply, &file.questions)?;
                stored_diff_hash(&mut file.diff_hash, &reply);
                file.questions.push(row);
                Ok::<_, anyhow::Error>(file)
            })
            .map_err(|error| anyhow::anyhow!("{error}"))?;
            Ok(WrittenPayload::Questions(updated.value))
        }
        ThreadKind::Note => {
            let path = annotation_store::path_of::<ErNotes>(&store, &scope)?;
            let missing = format!("{} is missing or unreadable", path.display());
            let updated = annotation_store::update_notes(&store, &scope, |current| {
                let mut file = match current {
                    Some(file) => file,
                    None if starts => ErNotes {
                        version: 1,
                        diff_hash: String::new(),
                        notes: Vec::new(),
                    },
                    None => bail!(missing),
                };
                let row = reply_row(&reply, &file.notes)?;
                stored_diff_hash(&mut file.diff_hash, &reply);
                file.notes.push(row);
                Ok::<_, anyhow::Error>(file)
            })
            .map_err(|error| anyhow::anyhow!("{error}"))?;
            Ok(WrittenPayload::Notes(updated.value))
        }
    }
}

pub enum ResolveOutcome {
    NotFound,
    Unreadable(String),
    /// The row is resolved; `updated` is the stored file, or none when it
    /// already was and nothing was written.
    Resolved {
        already_resolved: bool,
        updated: Option<WrittenPayload>,
    },
}

struct Resolution {
    at: String,
    commit: Option<String>,
}

fn mark_resolved(
    rows: &mut [PrivateAnnotation],
    kind: ThreadKind,
    id: &str,
    roots_only: bool,
    resolution: &Resolution,
) -> Result<Option<bool>> {
    let Some(row) = rows.iter_mut().find(|row| row.id == id) else {
        return Ok(None);
    };
    if roots_only && row.in_reply_to.is_some() {
        bail!(
            "resolve the top-level {} id, not a reply (flat threads)",
            kind.label()
        );
    }
    let already_resolved = row.resolved;
    if !already_resolved {
        row.resolved = true;
        row.resolved_at = Some(resolution.at.clone());
        row.resolved_by_commit.clone_from(&resolution.commit);
    }
    Ok(Some(already_resolved))
}

/// The one writer of question and note resolves, for MCP (`roots_only`) and
/// the workspace effect. Nothing is deleted.
pub(crate) fn resolve_thread_row(
    er_dir: &str,
    kind: ThreadKind,
    id: &str,
    roots_only: bool,
    commit: Option<&BranchCommit>,
) -> Result<ResolveOutcome> {
    let resolution = Resolution {
        at: now_rfc3339(),
        commit: commit.map(|commit| commit.sha().to_string()),
    };
    let (store, scope) = store_for(er_dir)?;
    let unreadable = |path: std::path::PathBuf, reason: &dyn std::fmt::Debug| {
        format!("parse corrupt annotation at {}: {reason:?}", path.display())
    };
    let id_owned = id.to_string();
    match kind {
        ThreadKind::Question => {
            let path = annotation_store::path_of::<ErQuestions>(&store, &scope)?;
            let mut file = match annotation_store::load_questions(&store, &scope)? {
                er_store::Loaded::Found(stored) => stored.value,
                er_store::Loaded::Absent => return Ok(ResolveOutcome::NotFound),
                er_store::Loaded::Unreadable(reason) => {
                    return Ok(ResolveOutcome::Unreadable(unreadable(path, &reason)))
                }
            };
            let Some(already_resolved) =
                mark_resolved(&mut file.questions, kind, id, roots_only, &resolution)?
            else {
                return Ok(ResolveOutcome::NotFound);
            };
            if already_resolved {
                return Ok(ResolveOutcome::Resolved {
                    already_resolved,
                    updated: None,
                });
            }
            let missing = format!("{} is missing or unreadable", path.display());
            let updated = annotation_store::update_questions(&store, &scope, move |current| {
                let mut file = current.context(missing)?;
                mark_resolved(
                    &mut file.questions,
                    kind,
                    &id_owned,
                    roots_only,
                    &resolution,
                )?
                .with_context(|| format!("{} not found: {id_owned}", kind.label()))?;
                Ok::<_, anyhow::Error>(file)
            })
            .map_err(|error| anyhow::anyhow!("{error}"))?;
            Ok(ResolveOutcome::Resolved {
                already_resolved,
                updated: Some(WrittenPayload::Questions(updated.value)),
            })
        }
        ThreadKind::Note => {
            let path = annotation_store::path_of::<ErNotes>(&store, &scope)?;
            let mut file = match annotation_store::load_notes(&store, &scope)? {
                er_store::Loaded::Found(stored) => stored.value,
                er_store::Loaded::Absent => return Ok(ResolveOutcome::NotFound),
                er_store::Loaded::Unreadable(reason) => {
                    return Ok(ResolveOutcome::Unreadable(unreadable(path, &reason)))
                }
            };
            let Some(already_resolved) =
                mark_resolved(&mut file.notes, kind, id, roots_only, &resolution)?
            else {
                return Ok(ResolveOutcome::NotFound);
            };
            if already_resolved {
                return Ok(ResolveOutcome::Resolved {
                    already_resolved,
                    updated: None,
                });
            }
            let missing = format!("{} is missing or unreadable", path.display());
            let updated = annotation_store::update_notes(&store, &scope, move |current| {
                let mut file = current.context(missing)?;
                mark_resolved(&mut file.notes, kind, &id_owned, roots_only, &resolution)?
                    .with_context(|| format!("{} not found: {id_owned}", kind.label()))?;
                Ok::<_, anyhow::Error>(file)
            })
            .map_err(|error| anyhow::anyhow!("{error}"))?;
            Ok(ResolveOutcome::Resolved {
                already_resolved,
                updated: Some(WrittenPayload::Notes(updated.value)),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::review::{Confidence, ErFileReview, ErReview, Finding};
    use er_store::sidecar_fixtures::write_sidecar;
    use std::collections::HashMap;

    /// The source label comes from `lens`, which holds the flat producer
    /// vocabulary — not `category`, which holds a defect kind.
    #[test]
    fn finding_source_reads_the_lens() {
        assert_eq!(finding_source("security"), "expert:security");
        assert_eq!(finding_source("simplifying"), "expert:simplifying");
        assert_eq!(finding_source("professor"), "professor");
        // Task-kind form, as arena-imported findings carry it.
        assert_eq!(finding_source("expert:api"), "expert:api");
        assert_eq!(finding_source("general"), "review");
        assert_eq!(finding_source(""), "review");
        // A defect kind is not a producer.
        assert_eq!(finding_source("correctness"), "review");
    }

    fn with_storage_root<F: FnOnce()>(f: F) {
        let dir = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), f);
    }

    fn sample_question(id: &str) -> PrivateAnnotation {
        PrivateAnnotation {
            id: id.to_string(),
            timestamp: "2026-01-01T00:00:00Z".into(),
            file: "src/a.rs".into(),
            hunk_index: Some(0),
            line_start: Some(10),
            line_end: None,
            line_content: "fn a() {}".into(),
            commit: None,
            line_text: Vec::new(),
            text: "Why?".into(),
            resolved: false,
            resolved_at: None,
            resolved_by_commit: None,
            stale: false,
            context_before: vec![],
            context_after: vec![],
            old_line_start: None,
            side: "RIGHT".to_string(),
            hunk_header: String::new(),
            anchor_status: "original".into(),
            relocated_at_hash: String::new(),
            in_reply_to: None,
            author: "You".into(),
            promoted_to: None,
            finding_ref: None,
            ai_action: None,
            blob_id: None,
        }
    }

    /// MCP resolves roots only; the workspace effect may resolve any row.
    #[test]
    fn an_mcp_resolve_refuses_a_reply_id() {
        with_storage_root(|| {
            let er_dir = resolve_pr_er_dir("acme", "widgets", 4).unwrap();
            std::fs::create_dir_all(&er_dir).unwrap();
            let mut reply = sample_question("q-reply");
            reply.in_reply_to = Some("q-root".into());
            let qs = ErQuestions {
                version: 1,
                diff_hash: "hash".into(),
                questions: vec![sample_question("q-root"), reply],
            };
            write_sidecar(Path::new(&er_dir), &qs);

            let refused =
                resolve_item_in_dir(&er_dir, ThreadKind::Question, "q-reply", None).unwrap_err();
            assert!(refused.to_string().contains("not a reply"), "{refused}");
            let ResolveOutcome::Resolved {
                already_resolved, ..
            } = resolve_thread_row(&er_dir, ThreadKind::Question, "q-reply", false, None).unwrap()
            else {
                panic!("the workspace resolve found no row");
            };
            assert!(!already_resolved);
        });
    }

    #[test]
    fn get_and_reply_roundtrip() {
        with_storage_root(|| {
            let er_dir = resolve_pr_er_dir("acme", "widgets", 5).unwrap();
            std::fs::create_dir_all(&er_dir).unwrap();
            let qs = ErQuestions {
                version: 1,
                diff_hash: "hash".into(),
                questions: vec![sample_question("q-root")],
            };
            write_sidecar(Path::new(&er_dir), &qs);

            let feedback =
                get_review_feedback_in_dir("acme", "widgets", 5, &er_dir, None, true).unwrap();
            assert_eq!(feedback.questions.len(), 1);
            assert!(feedback.findings.is_empty());

            let reply = reply_to_question_in_dir(&er_dir, "q-root", "Because.", None).unwrap();
            assert_eq!(reply.kind, "question");

            let feedback =
                get_review_feedback_in_dir("acme", "widgets", 5, &er_dir, None, true).unwrap();
            assert_eq!(feedback.questions.len(), 2);
            assert_eq!(feedback.questions[1].in_reply_to.as_deref(), Some("q-root"));
            assert_eq!(feedback.questions[1].author, "agent");
        });
    }

    #[test]
    fn finding_reply_persists() {
        with_storage_root(|| {
            let er_dir = resolve_pr_er_dir("acme", "widgets", 6).unwrap();
            std::fs::create_dir_all(&er_dir).unwrap();
            let finding = Finding {
                id: "f1".into(),
                severity: RiskLevel::High,
                lens: String::new(),
                category: "correctness".into(),
                raised_by: Vec::new(),
                providers: Vec::new(),
                title: "Bug".into(),
                description: "desc".into(),
                hunk_index: None,
                line_start: None,
                line_end: None,
                line_content: String::new(),
                place: er_core::attach::Place::Original,
                suggestion: String::new(),
                existing_code: None,
                improved_code: None,
                fix_anchor: er_core::review::FixAnchor::NoFix,
                related_files: vec![],
                outside_diff: false,
                pre_existing: false,
                confidence: Confidence::default(),
                verification_plan: String::new(),
                evidence: vec![],
                responses: vec![],
                resolved: false,
                resolved_note: String::new(),
                resolved_at: String::new(),
                promoted_to: None,
                pattern: String::new(),
                sites: Vec::new(),
                recurring: false,
                earlier_review: false,
                checked_line: None,
                context_before: Vec::new(),
                context_after: Vec::new(),
            };
            let review = ErReview {
                version: 1,
                diff_hash: "h".into(),
                created_at: String::new(),
                base_branch: String::new(),
                head_branch: String::new(),
                files: std::iter::once((
                    "a.rs".into(),
                    ErFileReview {
                        risk: RiskLevel::Low,
                        risk_reason: String::new(),
                        summary: String::new(),
                        findings: vec![finding],
                    },
                ))
                .collect::<HashMap<_, _>>(),
                file_hashes: HashMap::new(),
            };
            write_sidecar(Path::new(&er_dir), &review);

            reply_to_finding_in_dir(&er_dir, "f1", "Confirmed.").unwrap();
            let feedback =
                get_review_feedback_in_dir("acme", "widgets", 6, &er_dir, None, true).unwrap();
            assert_eq!(feedback.findings.len(), 1);
            assert_eq!(feedback.findings[0].responses[0].text, "Confirmed.");
        });
    }

    #[test]
    fn feedback_carries_the_pre_existing_flag_and_omits_it_when_false() {
        let finding = |pre_existing: bool| -> Finding {
            serde_json::from_value(serde_json::json!({
                "id": "f1",
                "severity": "high",
                "title": "Bug",
                "pre_existing": pre_existing,
            }))
            .unwrap()
        };

        let flagged = finding_to_item("a.rs", &finding(true));
        assert!(flagged.pre_existing);
        let json = serde_json::to_value(&flagged).unwrap();
        assert_eq!(json["pre_existing"], serde_json::Value::Bool(true));

        let plain = finding_to_item("a.rs", &finding(false));
        assert!(!plain.pre_existing);
        let json = serde_json::to_value(&plain).unwrap();
        assert!(json.get("pre_existing").is_none(), "{json}");
    }

    #[test]
    fn feedback_carries_fix_fields_and_omits_them_when_none() {
        let fixed: Finding = serde_json::from_value(serde_json::json!({
            "id": "f1",
            "severity": "high",
            "title": "Bug",
            "line_start": 4,
            "existing_code": "let a = b[i];",
            "improved_code": "let a = b.get(i);",
        }))
        .unwrap();
        let item = finding_to_item("a.rs", &fixed);
        assert_eq!(item.existing_code.as_deref(), Some("let a = b[i];"));
        assert_eq!(item.improved_code.as_deref(), Some("let a = b.get(i);"));
        let json = serde_json::to_value(&item).unwrap();
        assert_eq!(json["existing_code"], "let a = b[i];");
        assert_eq!(json["improved_code"], "let a = b.get(i);");

        let plain: Finding = serde_json::from_value(serde_json::json!({
            "id": "f2",
            "severity": "low",
            "title": "Nit",
        }))
        .unwrap();
        let json = serde_json::to_value(finding_to_item("a.rs", &plain)).unwrap();
        assert!(json.get("existing_code").is_none(), "{json}");
        assert!(json.get("improved_code").is_none(), "{json}");
    }

    #[test]
    fn resolve_note_hides_its_thread_from_default_feedback_and_keeps_replies() {
        with_storage_root(|| {
            let dir = tempfile::tempdir().unwrap();
            let er_dir = dir.path().to_string_lossy().to_string();
            let mut reply = sample_question("n-reply");
            reply.in_reply_to = Some("n-root".into());
            let notes = ErNotes {
                version: 1,
                diff_hash: "hash".into(),
                notes: vec![sample_question("n-root"), reply, sample_question("n-other")],
            };
            write_sidecar(Path::new(&er_dir), &notes);

            let resolved = resolve_item_in_dir(&er_dir, ThreadKind::Note, "n-root", None).unwrap();
            assert!(!resolved.already_resolved);
            assert!(
                resolve_item_in_dir(&er_dir, ThreadKind::Note, "n-root", None)
                    .unwrap()
                    .already_resolved
            );

            let open =
                get_review_feedback_in_dir("acme", "widgets", 9, &er_dir, None, false).unwrap();
            let open_ids: Vec<_> = open.notes.iter().map(|n| n.id.as_str()).collect();
            assert!(!open_ids.contains(&"n-root"));
            assert!(
                !open_ids.contains(&"n-reply"),
                "a resolved thread's replies must not show as open"
            );
            assert!(open_ids.contains(&"n-other"));

            let with_resolved =
                get_review_feedback_in_dir("acme", "widgets", 9, &er_dir, None, true).unwrap();
            assert_eq!(with_resolved.notes.len(), 3);

            let all = load_notes(&er_dir).unwrap();
            assert_eq!(all.notes.len(), 3, "resolve must not delete anything");
        });
    }

    #[test]
    fn resolve_question_marks_the_root_resolved() {
        with_storage_root(|| {
            let dir = tempfile::tempdir().unwrap();
            let er_dir = dir.path().to_string_lossy().to_string();
            let qs = ErQuestions {
                version: 1,
                diff_hash: "hash".into(),
                questions: vec![sample_question("q-root")],
            };
            write_sidecar(Path::new(&er_dir), &qs);

            resolve_item_in_dir(&er_dir, ThreadKind::Question, "q-root", None).unwrap();
            assert!(load_questions(&er_dir).unwrap().questions[0].resolved);
        });
    }

    #[test]
    fn resolve_refuses_a_reply_id_and_an_unknown_id() {
        with_storage_root(|| {
            let dir = tempfile::tempdir().unwrap();
            let er_dir = dir.path().to_string_lossy().to_string();
            let mut reply = sample_question("n-reply");
            reply.in_reply_to = Some("n-root".into());
            let notes = ErNotes {
                version: 1,
                diff_hash: "hash".into(),
                notes: vec![sample_question("n-root"), reply],
            };
            write_sidecar(Path::new(&er_dir), &notes);

            assert!(resolve_item_in_dir(&er_dir, ThreadKind::Note, "n-reply", None).is_err());
            assert!(resolve_item_in_dir(&er_dir, ThreadKind::Note, "n-missing", None).is_err());
            assert!(load_notes(&er_dir)
                .unwrap()
                .notes
                .iter()
                .all(|n| !n.resolved));
        });
    }

    #[test]
    fn local_bucket_feedback_roundtrip() {
        with_storage_root(|| {
            let dir = tempfile::tempdir().unwrap();
            let er_dir = dir.path().to_string_lossy().to_string();
            let qs = ErQuestions {
                version: 1,
                diff_hash: "hash".into(),
                questions: vec![sample_question("q-local")],
            };
            write_sidecar(Path::new(&er_dir), &qs);

            let feedback = get_review_feedback_in_dir(
                "acme",
                "widgets",
                9,
                &er_dir,
                Some("feature/local"),
                true,
            )
            .unwrap();
            assert_eq!(feedback.questions[0].id, "q-local");

            let reply = reply_to_question_in_dir(&er_dir, "q-local", "Answered.", None).unwrap();
            assert_eq!(reply.kind, "question");
            let feedback = get_review_feedback_in_dir(
                "acme",
                "widgets",
                9,
                &er_dir,
                Some("feature/local"),
                true,
            )
            .unwrap();
            assert_eq!(feedback.questions.len(), 2);
        });
    }

    #[test]
    fn an_mcp_reply_to_a_question_is_written_in_an_envelope() {
        with_storage_root(|| {
            let dir = tempfile::tempdir().unwrap();
            let er_dir = dir.path().to_string_lossy().to_string();
            let qs = ErQuestions {
                version: 1,
                diff_hash: "hash".into(),
                questions: vec![sample_question("q-root")],
            };
            write_sidecar(Path::new(&er_dir), &qs);

            reply_to_question_in_dir(&er_dir, "q-root", "Because.", None).unwrap();

            let raw: serde_json::Value = serde_json::from_str(
                &std::fs::read_to_string(Path::new(&er_dir).join("questions.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(raw["kind"], "questions");
            let stored: ErQuestions = serde_json::from_value(raw["payload"].clone()).unwrap();
            assert_eq!(stored.questions.len(), 2);
            assert_eq!(stored.questions[1].in_reply_to.as_deref(), Some("q-root"));
        });
    }

    #[test]
    fn an_mcp_reply_id_starts_with_its_prefix() {
        with_storage_root(|| {
            let dir = tempfile::tempdir().unwrap();
            let er_dir = dir.path().to_string_lossy().to_string();
            let qs = ErQuestions {
                version: 1,
                diff_hash: "hash".into(),
                questions: vec![sample_question("q-root")],
            };
            write_sidecar(Path::new(&er_dir), &qs);
            let notes = ErNotes {
                version: 1,
                diff_hash: "hash".into(),
                notes: vec![sample_question("n-root")],
            };
            write_sidecar(Path::new(&er_dir), &notes);

            let question = reply_to_question_in_dir(&er_dir, "q-root", "Because.", None).unwrap();
            let note = reply_to_note_in_dir(&er_dir, "n-root", "Because.", None).unwrap();

            assert!(question.id.starts_with("q-"), "{}", question.id);
            assert!(note.id.starts_with("n-"), "{}", note.id);
            assert!(
                question.id.trim_start_matches("q-").contains('-'),
                "q-<millis>-<seq>: {}",
                question.id
            );
        });
    }

    #[test]
    fn an_mcp_reply_to_a_corrupt_file_is_an_error() {
        with_storage_root(|| {
            let dir = tempfile::tempdir().unwrap();
            let er_dir = dir.path().to_string_lossy().to_string();
            let path = Path::new(&er_dir).join("questions.json");
            std::fs::write(&path, "{ not json").unwrap();

            let error = reply_to_question_in_dir(&er_dir, "q-root", "Because.", None).unwrap_err();
            assert!(
                error.to_string().contains("parse corrupt"),
                "a corrupt file must be reported as corrupt, not as a missing parent: {error}"
            );
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                "{ not json",
                "a corrupt file is left alone"
            );
        });
    }
}
