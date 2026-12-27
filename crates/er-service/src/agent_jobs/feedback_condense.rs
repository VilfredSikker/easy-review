use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::time::Instant;

use er_agent::feedback_condense_prompt::{
    build_feedback_condense_prompt, FEEDBACK_CONDENSE_JSON_BEGIN, FEEDBACK_CONDENSE_JSON_END,
    FEEDBACK_CONDENSE_TASK_KIND, FEEDBACK_REPLIES_BEGIN, FEEDBACK_REPLIES_END,
};
use er_core::activity::{ActivityStep, StepResult};
use er_core::github_feedback::{
    attribute, Attribution, Authors, HarvestPr, Trusted, VOTE_MAX_PROPOSAL_PRS,
};
use er_core::invisible::{is_invisible, EMOJI_SELECTOR};
use er_core::memory::{
    fence_untrusted, fresh_agent_entry_id, MemoryEntry, MemoryOrigin, MemoryProposal as Provenance,
    MemorySource,
};
use er_core::memory_feedback::excerpt;
use er_core::pr_bot_post::{comment_title, parse_marker};
use er_core::proposals::{self, MemoryProposal, ProposalContext, ProposalError};
use er_core::slug::repo_name;
use serde_json::Value;

use crate::headless::repo_memory::admit_memory_proposals;
use crate::setup::{agent_name, execute, prepare, status, SetupRun, STEP_GITHUB_REPLIES};

pub const REPLIES_FLOW: &str = "github_replies";
pub const MAX_THREADS: usize = 40;
pub const MAX_INPUT_BYTES: usize = 24 * 1024;
pub const MAX_REPLY_BYTES: usize = 64 * 1024;
pub const NOTE_NO_REPLIES: &str = "no_replies";
pub const NOTE_AGENT_FAILED: &str = "agent_failed";
pub const NOTE_REFUSED: &str = "agent_refused";
pub const NOTE_MEMORY_FULL: &str = "memory_full";
const COMMENT_OPEN: &str = "<!--";
const COMMENT_CLOSE: &str = "-->";
const STRIPPED: [&str; 5] = [
    COMMENT_CLOSE,
    FEEDBACK_CONDENSE_JSON_BEGIN,
    FEEDBACK_CONDENSE_JSON_END,
    FEEDBACK_REPLIES_BEGIN,
    FEEDBACK_REPLIES_END,
];

pub fn note_text(code: &str) -> Option<&'static str> {
    match code {
        NOTE_NO_REPLIES => Some("no trusted replies to read"),
        NOTE_AGENT_FAILED => Some("the agent did not finish"),
        NOTE_REFUSED => Some("the agent's reply was refused"),
        NOTE_MEMORY_FULL => Some("memory holds too many waiting entries"),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyThread {
    pub signal: String,
    pub pr: u64,
    pub file: String,
    pub title: String,
    pub replies: Vec<String>,
}

pub fn signal_id(comment: u64) -> String {
    format!("gh-{comment}")
}

pub fn reply_threads(harvest: &[HarvestPr], authors: &Authors) -> Vec<ReplyThread> {
    let trust = Trusted::from_harvest(harvest, authors);
    let mut out = Vec::new();
    for pr in harvest {
        for thread in &pr.threads {
            let Some(root) = thread
                .comments
                .iter()
                .find(|comment| comment.reply_to.is_none())
                .or_else(|| thread.comments.first())
            else {
                continue;
            };
            if !matches!(
                attribute(&root.author, &root.body, authors),
                Attribution::ErFinding(_)
            ) {
                continue;
            }
            let replies: Vec<String> = thread
                .comments
                .iter()
                .filter(|comment| comment.id != root.id && parse_marker(&comment.body).is_none())
                .filter(|comment| {
                    !authors.is_bot(&comment.author)
                        && trust.is_trusted(&comment.author.login, authors)
                })
                .map(|comment| clean_excerpt(&comment.body))
                .filter(|text| !text.is_empty())
                .collect();
            if replies.is_empty() {
                continue;
            }
            out.push(ReplyThread {
                signal: signal_id(root.id),
                pr: pr.number,
                file: clean_excerpt(&thread.path),
                title: clean_excerpt(&comment_title(&root.body)),
                replies,
            });
        }
    }
    out
}

pub fn clean_excerpt(raw: &str) -> String {
    let mut text: String = raw
        .chars()
        .filter(|ch| !is_invisible(*ch) && *ch != EMOJI_SELECTOR)
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    loop {
        let next = strip_markers(&text);
        if next == text {
            break;
        }
        text = next;
    }
    excerpt(&text)
}

fn strip_markers(text: &str) -> String {
    STRIPPED
        .iter()
        .fold(drop_comments(text), |text, token| drop_token(&text, token))
}

fn drop_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(COMMENT_OPEN) {
        out.push_str(before);
        rest = after.split_once(COMMENT_CLOSE).map_or("", |(_, tail)| tail);
    }
    out.push_str(rest);
    out
}

fn drop_token(text: &str, token: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let needle = token.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (found, _) in lower.match_indices(&needle) {
        out.push_str(text.get(at..found).unwrap_or_default());
        at = found + needle.len();
    }
    out.push_str(text.get(at..).unwrap_or_default());
    out
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Input {
    pub text: String,
    pub signals: BTreeSet<String>,
    pub prs: BTreeMap<String, u64>,
    pub left_out: usize,
}

fn thread_block(thread: &ReplyThread) -> String {
    let mut lines = vec![
        format!(
            "signal {} · PR #{} · {}",
            thread.signal, thread.pr, thread.file
        ),
        format!("finding: {}", thread.title),
    ];
    lines.extend(thread.replies.iter().map(|reply| format!("reply: {reply}")));
    lines.join("\n")
}

pub fn render(threads: &[ReplyThread]) -> Input {
    let mut input = Input::default();
    for (at, thread) in threads.iter().enumerate() {
        let fenced = fence_untrusted(&thread_block(thread));
        let joined = usize::from(!input.text.is_empty());
        if at >= MAX_THREADS || input.text.len() + joined + fenced.len() > MAX_INPUT_BYTES {
            input.left_out = threads.len() - at;
            break;
        }
        if joined == 1 {
            input.text.push('\n');
        }
        input.text.push_str(&fenced);
        input.signals.insert(thread.signal.clone());
        input.prs.insert(thread.signal.clone(), thread.pr);
    }
    input
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    TooLarge(usize),
    NoBlock,
    Invalid(ProposalError),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge(bytes) => {
                write!(
                    f,
                    "the reply is {bytes} bytes; the limit is {MAX_REPLY_BYTES}"
                )
            }
            Self::NoBlock => write!(f, "the reply holds no {FEEDBACK_CONDENSE_JSON_BEGIN} block"),
            Self::Invalid(error) => error.fmt(f),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Validated {
    pub memory: Vec<MemoryProposal>,
    pub dropped: Vec<String>,
}

pub fn validate_reply(reply: &str, signals: &BTreeSet<String>) -> Result<Validated, Refusal> {
    if reply.len() > MAX_REPLY_BYTES {
        return Err(Refusal::TooLarge(reply.len()));
    }
    let body = er_core::marked_block::last_marked_block(
        reply,
        FEEDBACK_CONDENSE_JSON_BEGIN,
        FEEDBACK_CONDENSE_JSON_END,
    )
    .ok_or(Refusal::NoBlock)?;
    let mut value: Value = serde_json::from_str(body.trim())
        .map_err(|error| Refusal::Invalid(ProposalError::NotJson(error.to_string())))?;
    let mut dropped = Vec::new();
    if let Value::Object(top) = &mut value {
        if top.remove("knowledge").is_some() {
            dropped.push("knowledge proposals are not asked for here".to_string());
        }
    }
    let doc_ids = BTreeSet::new();
    let held = proposals::validate(
        &value.to_string(),
        &ProposalContext {
            doc_ids: &doc_ids,
            run_evidence: signals,
        },
    )
    .map_err(Refusal::Invalid)?;
    dropped.extend(held.dropped);
    Ok(Validated {
        memory: held.memory,
        dropped,
    })
}

pub fn entries(
    proposals: &[MemoryProposal],
    input: &Input,
    run_id: &str,
    now: &str,
) -> Vec<MemoryEntry> {
    proposals
        .iter()
        .map(|proposal| {
            let prs: BTreeSet<u64> = proposal
                .evidence
                .iter()
                .filter_map(|signal| input.prs.get(signal).copied())
                .collect();
            MemoryEntry {
                id: fresh_agent_entry_id(),
                text: proposal.text.clone(),
                source: MemorySource::User,
                origin: MemoryOrigin::User,
                evidence: Vec::new(),
                enabled: false,
                created_at: now.to_string(),
                updated_at: now.to_string(),
                edited: false,
                scope: proposal.scope.clone(),
                kind: proposal.kind.clone(),
                proposal: Some(Provenance {
                    run: run_id.to_string(),
                    pr: None,
                    flow: REPLIES_FLOW.to_string(),
                    from_contributor: false,
                    finding_keys: proposal.evidence.clone(),
                    votes_up: None,
                    votes_down: None,
                    prs: prs.into_iter().take(VOTE_MAX_PROPOSAL_PRS).collect(),
                    extra: serde_json::Map::new(),
                }),
                extra: serde_json::Map::new(),
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condensed {
    result: StepResult,
    note: Option<&'static str>,
    agent: Option<String>,
    took_ms: u64,
    proposed: Vec<MemoryEntry>,
}

pub type Admitted = Result<usize, String>;

fn elapsed(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn folded(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Condensed {
    fn stopped(
        result: StepResult,
        note: &'static str,
        agent: Option<String>,
        started: Instant,
    ) -> Self {
        Self {
            result,
            note: Some(note),
            agent,
            took_ms: elapsed(started),
            proposed: Vec::new(),
        }
    }

    pub fn proposed(&self) -> &[MemoryEntry] {
        &self.proposed
    }

    pub fn apply(&self, entries: &mut Vec<MemoryEntry>) -> Admitted {
        let fresh: Vec<MemoryEntry> = self
            .proposed
            .iter()
            .filter(|entry| {
                !entries
                    .iter()
                    .any(|held| folded(&held.text) == folded(&entry.text))
            })
            .cloned()
            .collect();
        if fresh.is_empty() {
            return Ok(0);
        }
        admit_memory_proposals(entries, fresh)
            .map(|admitted| admitted.len())
            .map_err(|error| error.to_string())
    }

    fn outcome(&self, admitted: &Admitted) -> (StepResult, Option<&'static str>, bool) {
        match (&self.result, admitted) {
            (StepResult::Done, Ok(0)) => (StepResult::Unchanged, self.note, false),
            (StepResult::Done, Ok(_)) => (StepResult::Done, self.note, true),
            (StepResult::Done, Err(_)) => (StepResult::Failed, Some(NOTE_MEMORY_FULL), false),
            (other, _) => (other.clone(), self.note, false),
        }
    }

    pub fn failure(&self, admitted: &Admitted) -> Option<&'static str> {
        match self.outcome(admitted) {
            (StepResult::Failed, note, _) => note.and_then(note_text),
            _ => None,
        }
    }

    pub fn row(&self, admitted: &Admitted) -> ActivityStep {
        let (result, note, wrote) = self.outcome(admitted);
        ActivityStep {
            wrote: if wrote {
                vec![crate::activity::MEMORY_SUBJECT.to_string()]
            } else {
                Vec::new()
            },
            took_ms: self.took_ms,
            note: note.map(str::to_string),
            ..ActivityStep::new(STEP_GITHUB_REPLIES, self.agent.clone(), result)
        }
    }
}

pub fn condense(run: &SetupRun<'_>, threads: &[ReplyThread], run_id: &str) -> Condensed {
    let started = Instant::now();
    let input = render(threads);
    if input.signals.is_empty() {
        return Condensed::stopped(StepResult::Skipped, NOTE_NO_REPLIES, None, started);
    }
    let agent = agent_name(run);
    status(
        run.log,
        format!(
            "setup: sending {} GitHub reply threads to the agent ({} left out past the cap)",
            input.signals.len(),
            input.left_out
        ),
    );
    let request = run.request;
    let prompt =
        build_feedback_condense_prompt(&repo_name(&request.owner, &request.repo), &input.text);
    let reply = prepare(run, FEEDBACK_CONDENSE_TASK_KIND, prompt, None)
        .and_then(|job| execute(run, FEEDBACK_CONDENSE_TASK_KIND, job));
    let reply = match reply {
        Ok(reply) => reply,
        Err(error) => {
            status(
                run.log,
                format!("setup: the GitHub replies agent did not finish: {error:#}"),
            );
            return Condensed::stopped(StepResult::Failed, NOTE_AGENT_FAILED, Some(agent), started);
        }
    };
    let validated = match validate_reply(&reply, &input.signals) {
        Ok(validated) => validated,
        Err(refusal) => {
            status(
                run.log,
                format!("setup: the GitHub replies agent's reply was refused: {refusal}"),
            );
            return Condensed::stopped(StepResult::Failed, NOTE_REFUSED, Some(agent), started);
        }
    };
    for dropped in &validated.dropped {
        status(
            run.log,
            format!("setup: a GitHub replies proposal was dropped: {dropped}"),
        );
    }
    let now = er_core::clock::now_rfc3339();
    Condensed {
        result: StepResult::Done,
        note: None,
        agent: Some(agent),
        took_ms: elapsed(started),
        proposed: entries(&validated.memory, &input, run_id, &now),
    }
}

#[cfg(test)]
mod tests;
