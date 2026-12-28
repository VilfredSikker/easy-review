pub mod context;
pub mod run;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub use context::{content_ask_tab, AnswerTarget, AskContext, AskTab};
pub use run::{AskHooks, AskedTab};

pub const DEFAULT_ASK_AI_PROMPT: &str = "Elaborate on this and answer any question directly.";

pub(crate) const VALIDATE_CARD_AI_PROMPT: &str = r#"Validate whether this review note is still accurate against the code under review.

Read the code under review before concluding: if the system context has a "Revision under review" section, follow it; otherwise use Read / grep / rg in the repository (see system context for repo_root and diff excerpt). Up to ~10 reads for this finding; cite file:line evidence.

Reply in markdown with:
1. **Verdict**: Confirmed | Outdated | Needs context | Unclear
2. **Evidence**: What in the code supports your verdict (cite file:line when possible)
3. **Recommendation**: What the reviewer should do next

Be concise. If the concern is already addressed in the current diff, say so clearly."#;

const ANSWER_QUESTION_AI_PROMPT: &str = r#"Answer and elaborate on this review question against the code under review.

Read the code under review before answering: if the system context has a "Revision under review" section, follow it; otherwise use Read / grep / rg in the repository (see system context for repo_root and diff excerpt). Up to ~10 reads; cite file:line evidence.

Reply in markdown with:
1. **Answer**: A direct answer to the question.
2. **Details**: Relevant context from the code (cite file:line when possible).
3. **Follow-ups**: Anything the reviewer should double-check or decide.

Be concise and concrete."#;

const ANSWER_NOTE_AI_PROMPT: &str = r#"Assess this review note against the code under review. The note is an instruction the reviewer intends to hand to a coding agent.

Read the code under review before answering: if the system context has a "Revision under review" section, follow it; otherwise use Read / grep / rg in the repository (see system context for repo_root and diff excerpt). Up to ~10 reads; cite file:line evidence. Do not edit any file.

Reply in markdown with:
1. **Assessment**: Whether the requested change is right, and why.
2. **Details**: What the change would touch (cite file:line when possible).
3. **Risks**: Anything that could break, or that the note leaves undecided.

Be concise and concrete."#;

const ELABORATE_QUESTION_AI_PROMPT: &str = r#"Rewrite this review question so it stands on its own, without the diff beside it.

Read the code under review to learn what the question refers to: if the system context has a "Revision under review" section, follow it; otherwise use Read / grep / rg in the repository (see system context for repo_root and diff excerpt). Up to ~10 reads.

The rewritten question must:
- name the file and the lines or symbol it is about;
- state the relevant facts from the code that make the question worth asking;
- say what a good answer has to settle.

Do not answer the question. Keep the reviewer's intent and tone; do not add concerns they did not raise.
Reply with only the rewritten question in markdown — no preamble, no heading."#;

const ELABORATE_NOTE_AI_PROMPT: &str = r#"Rewrite this review note into a self-contained instruction for a coding agent that will not see the diff.

Read the code under review to learn what the note refers to: if the system context has a "Revision under review" section, follow it; otherwise use Read / grep / rg in the repository (see system context for repo_root and diff excerpt). Up to ~10 reads. Do not edit any file.

The instruction must:
- name the file and the lines, job, function or other symbol to change;
- state the exact change to make;
- state the expected outcome, and anything that must stay unchanged when the note implies it.

Keep the reviewer's intent; do not widen the change beyond what the note asks.
Reply with only the instruction in markdown — no preamble, no heading."#;

pub fn card_action_prompt(thread_id: &str, ai_action: &str) -> Option<&'static str> {
    let is_note = thread_id.starts_with("n-");
    if !is_note && !thread_id.starts_with("q-") {
        return None;
    }
    match (ai_action, is_note) {
        (er_core::annotations::AI_ACTION_ELABORATE, false) => Some(ELABORATE_QUESTION_AI_PROMPT),
        (er_core::annotations::AI_ACTION_ELABORATE, true) => Some(ELABORATE_NOTE_AI_PROMPT),
        (er_core::annotations::AI_ACTION_ASK, false) => Some(ANSWER_QUESTION_AI_PROMPT),
        (er_core::annotations::AI_ACTION_ASK, true) => Some(ANSWER_NOTE_AI_PROMPT),
        _ => None,
    }
}

pub(crate) fn card_model(picked: Option<String>, agent_model: String) -> Option<String> {
    picked.or_else(|| (!agent_model.trim().is_empty()).then_some(agent_model))
}

pub(crate) fn card_progress() -> er_agent::card_job::ProgressSink {
    Arc::new(|line: &str| {
        log::debug!("card ai: {line}");
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingAiReply {
    pub started_at_ms: u64,
    pub ai_action: Option<&'static str>,
}

pub type PendingAiReplies = Arc<Mutex<HashMap<String, PendingAiReply>>>;

#[derive(Clone, Default)]
pub struct AiReplyJobs {
    replies: PendingAiReplies,
    revision: Arc<AtomicU64>,
    moved: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl AiReplyJobs {
    pub fn new(moved: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            replies: Arc::default(),
            revision: Arc::default(),
            moved: Some(Arc::new(moved)),
        }
    }

    pub fn replies(&self) -> &PendingAiReplies {
        &self.replies
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub fn insert(&self, key: String, reply: PendingAiReply) {
        if let Ok(mut replies) = self.replies.lock() {
            replies.insert(key, reply);
        }
        self.bump();
    }

    pub fn remove<'a>(&self, keys: impl IntoIterator<Item = &'a str>) {
        let mut removed = false;
        if let Ok(mut replies) = self.replies.lock() {
            for key in keys {
                removed |= replies.remove(key).is_some();
            }
        }
        if removed {
            self.bump();
        }
    }

    fn bump(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        if let Some(moved) = &self.moved {
            moved();
        }
    }
}

#[cfg(test)]
mod context_tests;
#[cfg(test)]
mod tests;
