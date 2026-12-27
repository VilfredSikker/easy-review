//! Running a card ask: Ask AI, Validate and Elaborate on a thread or a
//! finding. Each reads the tab it is handed, by the rules in `context`, and
//! the provider, model and effort of the saved selection. The reply being
//! written stays in the pending set until the answer lands, which goes to the
//! tab's actor as `SubmitAiReply` or `AppendFindingResponse` with the
//! context the ask captured: a tab that moved to another view, lost the focus
//! or closed meanwhile still gets the answer in the bucket it asked from.
//!
//! The provider runs on a thread of its own, off the actor and off the task
//! host: an ask takes no queue position and shows no task row (ADR 0074).
//! Like every agent spawn it runs through `JobRunner`, in the background
//! workload of the slot pool (ADR 0021).

use std::sync::Arc;

use crate::tab_key::TabKey;
use er_agent::card_job::{plan_card_ai_invocation, CardAiInvocation, CardReply, ProgressSink};
use er_core::annotations::{AI_ACTION_ASK, AI_ACTION_ELABORATE};
use er_core::comments::CommentType;
use er_core::config::ErConfig;
use er_core::tabs_record::TabDescriptor;
use er_github::ports::Ports;

use super::context::{self, content_ask_tab, AnswerTarget, AskContext};
use super::{
    card_action_prompt, card_model, card_progress, AiReplyJobs, PendingAiReply,
    DEFAULT_ASK_AI_PROMPT, VALIDATE_CARD_AI_PROMPT,
};
use crate::content::TabContent;
use crate::error::WorkspaceError;
use crate::protocol::{AnnotationTarget, Command, Reply, TabContext};

#[derive(Clone)]
pub struct AskedTab {
    pub key: TabKey,
    pub workspace: String,
    pub descriptor: TabDescriptor,
    pub content: Arc<TabContent>,
}

pub type SendHook = Arc<dyn Fn(&str, Command) -> Result<Reply, WorkspaceError> + Send + Sync>;

pub type ContentHook = Arc<dyn Fn(TabKey, &TabDescriptor) -> Option<Arc<TabContent>> + Send + Sync>;

/// What a front end does for an ask. Taken per call, so er-service holds no
/// front end's state.
#[derive(Clone)]
pub struct AskHooks {
    pub ports: Ports,
    /// The settings view's config, read when the ask starts.
    pub config: Arc<ErConfig>,
    pub send: SendHook,
    pub content: ContentHook,
    pub notify: Arc<dyn Fn(String) + Send + Sync>,
    /// Runs after an answer lands, with the asking tab's repo root.
    pub landed: Arc<dyn Fn(&str) + Send + Sync>,
}

pub fn ask(
    hooks: &AskHooks,
    replies: &AiReplyJobs,
    tab: &AskedTab,
    thread_id: String,
    prompt: String,
) -> Result<(), String> {
    let prompt = if prompt.trim().is_empty() {
        card_action_prompt(&thread_id, AI_ACTION_ASK).map_or(prompt, str::to_string)
    } else {
        prompt
    };
    ask_thread(hooks, replies, tab, thread_id, prompt, Some(AI_ACTION_ASK))
}

pub fn elaborate(
    hooks: &AskHooks,
    replies: &AiReplyJobs,
    tab: &AskedTab,
    thread_id: String,
) -> Result<(), String> {
    let prompt = card_action_prompt(&thread_id, AI_ACTION_ELABORATE)
        .ok_or_else(|| "Elaborate works on questions and notes only".to_string())?;
    ask_thread(
        hooks,
        replies,
        tab,
        thread_id,
        prompt.to_string(),
        Some(AI_ACTION_ELABORATE),
    )
}

pub fn validate(
    hooks: &AskHooks,
    replies: &AiReplyJobs,
    tab: &AskedTab,
    thread_id: Option<String>,
    finding_id: Option<String>,
) -> Result<(), String> {
    let finding = finding_id.or_else(|| {
        let thread = thread_id.as_deref()?;
        context::finding_id_for_thread(&tab.content.ai.state, thread)
    });
    let prompt = VALIDATE_CARD_AI_PROMPT.to_string();
    if let Some(finding_id) = finding {
        return ask_finding(hooks, replies, tab, finding_id, prompt);
    }
    let thread_id = thread_id.ok_or_else(|| "thread_id or finding_id is required".to_string())?;
    ask_thread(hooks, replies, tab, thread_id, prompt, None)
}

/// The AI-assisted reply on a finding: an ask in the finding's thread, which
/// the caller has just created or found (`ReplyToFinding` with
/// `ai_assist`). The prompt leads with the finding's title and description,
/// then `body`, or the default ask when it is empty.
pub fn ask_on_finding_thread(
    hooks: &AskHooks,
    replies: &AiReplyJobs,
    tab: &AskedTab,
    root_id: String,
    finding: (&str, &str),
    body: &str,
) -> Result<(), String> {
    let (title, description) = finding;
    let prompt = if body.trim().is_empty() {
        DEFAULT_ASK_AI_PROMPT
    } else {
        body
    };
    let prompt = format!("Finding: {title}\n\n{description}\n\n---\n\n{prompt}");
    ask_thread(hooks, replies, tab, root_id, prompt, Some(AI_ACTION_ASK))
}

/// The tab's content with the finding's file parsed, so the finding's line
/// content reads its hunks. A stub is parsed on the tab's actor, the one
/// parse path, within its reply bound.
pub fn parsed_for_finding(hooks: &AskHooks, tab: &AskedTab, finding_id: &str) -> Arc<TabContent> {
    let content = Arc::clone(&tab.content);
    let Ok(context::FindingFields { file, .. }) =
        context::lookup_finding_fields(&content.ai.state, finding_id)
    else {
        return content;
    };
    let stub = content.diff.meta.lazy
        && content
            .diff
            .files
            .iter()
            .any(|f| f.path == file && f.hunks.is_empty() && !f.compacted);
    if !stub {
        return content;
    }
    let parse = Command::ParseFiles {
        key: tab.key,
        paths: vec![file],
        expand: false,
    };
    if (hooks.send)(&tab.workspace, parse).is_err() {
        return content;
    }
    (hooks.content)(tab.key, &tab.descriptor).unwrap_or(content)
}

pub fn selection(config: &ErConfig) -> (Option<String>, Option<String>, Option<String>) {
    let selection = crate::runs::selection(config);
    (selection.provider_id, selection.model_id, selection.effort)
}

enum Answer {
    Thread {
        target: AnswerTarget,
        reply_to: String,
        ai_action: Option<&'static str>,
    },
    Finding {
        finding_id: String,
    },
}

struct Asked {
    key: TabKey,
    workspace: String,
    context: TabContext,
    ask: AskContext,
    system: String,
    answer: Answer,
    prompt: String,
}

type Built = (TabContext, AskContext, Answer);

pub fn ask_thread(
    hooks: &AskHooks,
    replies: &AiReplyJobs,
    tab: &AskedTab,
    thread_id: String,
    prompt: String,
    ai_action: Option<&'static str>,
) -> Result<(), String> {
    context::thread_exists(&tab.content.ai.state, &thread_id)?;
    let pending = (thread_id.clone(), ai_action);
    start(hooks, replies, tab, pending, prompt, move |hooks, tab| {
        let content = content_ask_tab(&hooks.ports, &tab.content);
        let (ask, target) = context::thread_ask(content, &thread_id)?;
        let answer = Answer::Thread {
            target,
            reply_to: thread_id,
            ai_action,
        };
        Ok((tab.content.context.clone(), ask, answer))
    });
    Ok(())
}

fn ask_finding(
    hooks: &AskHooks,
    replies: &AiReplyJobs,
    tab: &AskedTab,
    finding_id: String,
    prompt: String,
) -> Result<(), String> {
    context::lookup_finding_fields(&tab.content.ai.state, &finding_id)?;
    let pending = (format!("finding:{finding_id}"), None);
    start(hooks, replies, tab, pending, prompt, move |hooks, tab| {
        let content = parsed_for_finding(hooks, tab, &finding_id);
        let ask = context::finding_ask(content_ask_tab(&hooks.ports, &content), &finding_id)?;
        Ok((content.context.clone(), ask, Answer::Finding { finding_id }))
    });
    Ok(())
}

fn start(
    hooks: &AskHooks,
    replies: &AiReplyJobs,
    tab: &AskedTab,
    pending: (String, Option<&'static str>),
    prompt: String,
    build: impl FnOnce(&AskHooks, &AskedTab) -> Result<Built, String> + Send + 'static,
) {
    let (pending, ai_action) = pending;
    replies.insert(
        pending.clone(),
        PendingAiReply {
            started_at_ms: er_core::clock::now_epoch_ms(),
            ai_action,
        },
    );
    let prompt = if prompt.trim().is_empty() {
        DEFAULT_ASK_AI_PROMPT.to_string()
    } else {
        prompt
    };
    let hooks = hooks.clone();
    let tab = tab.clone();
    let pending = Pending {
        replies: replies.clone(),
        key: pending,
    };
    std::thread::spawn(move || {
        let pending = pending;
        let (context, mut ask, answer) = match build(&hooks, &tab) {
            Ok(built) => built,
            Err(error) => {
                drop(pending);
                (hooks.notify)(format!("AI ask not started: {error}"));
                return;
            }
        };
        ask.fetch_missing_head(&*hooks.ports.git);
        let config = &hooks.config;
        let (provider, model, effort) = selection(config);
        let invocation = plan_card_ai_invocation(
            config,
            provider.as_deref(),
            model.as_deref(),
            effort.as_deref(),
            ask.work_dir.clone(),
        );
        let model = card_model(model, config.agent.model.clone());
        let asked = Asked {
            key: tab.key,
            workspace: tab.workspace.clone(),
            context,
            system: ask.system_prompt(),
            ask,
            answer,
            prompt,
        };
        let body = answer_of(&invocation, &asked, model.as_deref());
        land(&hooks, &asked, body);
        drop(pending);
        (hooks.landed)(&asked.ask.repo_root);
    });
}

struct Pending {
    replies: AiReplyJobs,
    key: String,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.replies.remove([self.key.as_str()]);
    }
}

fn answer_of(invocation: &CardAiInvocation, asked: &Asked, model: Option<&str>) -> String {
    run_card_ai_subprocess(
        invocation,
        &asked.system,
        &asked.ask.user_prompt(&asked.prompt),
        model,
        Some(card_progress()),
    )
    .into_inner()
}

/// Sends the answer, with the context the ask captured, to the actor that
/// held the asking tab, whatever the registry lists or shows by now.
fn land(hooks: &AskHooks, asked: &Asked, body: String) {
    let (key, context) = (asked.key, asked.context.clone());
    let command = match &asked.answer {
        Answer::Thread {
            target,
            reply_to,
            ai_action,
        } => Command::SubmitAiReply {
            key,
            context,
            target: AnnotationTarget {
                file: target.file.clone(),
                hunk_idx: target.hunk_idx,
                line_num: target.line_num,
                line_num_end: None,
            },
            body,
            ai_action: match target.kind {
                CommentType::Question | CommentType::Note => ai_action.map(str::to_string),
                CommentType::GitHubComment => None,
            },
            kind: target.kind,
            reply_to: reply_to.clone(),
        },
        Answer::Finding { finding_id } => Command::AppendFindingResponse {
            key,
            context,
            finding_id: finding_id.clone(),
            body,
        },
    };
    if let Err(error) = (hooks.send)(&asked.workspace, command) {
        (hooks.notify)(format!("Failed to save the AI answer: {error}"));
    }
}

fn fake_claude() -> Option<String> {
    #[cfg(any(test, feature = "test-support"))]
    {
        er_store::root::var("ER_FAKE_CLAUDE")
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        None
    }
}

pub(crate) fn run_card_ai_subprocess(
    invocation: &CardAiInvocation,
    system: &str,
    user: &str,
    model: Option<&str>,
    progress: Option<ProgressSink>,
) -> CardReply {
    er_agent::card_job::run_card_ai_subprocess(
        invocation,
        system,
        user,
        model,
        progress,
        fake_claude(),
    )
}
