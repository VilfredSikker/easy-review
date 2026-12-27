use std::collections::{HashMap, HashSet};
use std::time::Instant;

use er_core::activity::{ActivityStep, StepResult};
use er_core::dispositions::DispositionKind;
use er_core::github_feedback::{
    apply_votes, attribute, signals, suggestion_applied, vote_rule, Attribution, Author, Authors,
    HarvestComment, HarvestPr, HarvestReview, HarvestThread, Reaction, Vote,
};
use er_core::memory::MemoryEntry;
use er_core::memory_condense::apply_rule;
use er_core::memory_feedback::{
    excerpt, DispositionFacts, FeedbackEvent, FeedbackKind, FeedbackScope, FeedbackSubject, Trust,
    FEEDBACK_FIELD_MAX_CHARS, VIEWER_VOTE_KEY_PREFIX,
};
use er_core::pr_bot_post::comment_title;
use er_github::{
    CommentVoters, FeedbackComment, FeedbackPr, FeedbackReview, FeedbackThread, GhError, PrFeedback,
};
use er_store::kinds::memory_feedback::collect_feedback;
use er_store::ArtifactStore;

use super::{status, SetupRequest, SetupRun, STEP_GITHUB_FEEDBACK};
use crate::agent_jobs::feedback_condense::{condense, reply_threads, Condensed, ReplyThread};
use crate::agent_jobs::memory_condense::rule_input;

pub const READ_AGAIN_ACTION: &str = "read_again";
pub const NOTE_TURNED_OFF: &str = "turned_off";
pub const NOTE_BUDGET_LOW: &str = "budget_low";
pub const NOTE_NO_LOGIN: &str = "no_gh_login";
pub const NOTE_RATE_LIMITED: &str = "rate_limited";
pub const NOTE_GITHUB_ERROR: &str = "github_error";
pub const BUDGET_MARGIN: u64 = 3;
pub const MAX_FILE_READS_PER_PR: usize = 3;
pub const MAX_FILE_READS_PER_RUN: usize = 100;
const LIST_PAGE: usize = 50;
const REACTOR_ESTIMATE_PRS: usize = 12;
const MAX_FILE_BYTES: usize = 1024 * 1024;
const COMMITS_LIMIT: usize = 100;
const APPLY_SUGGESTION: &str = "apply suggestion";

pub fn estimate(prs: usize) -> usize {
    prs.div_ceil(LIST_PAGE) + prs + prs.div_ceil(REACTOR_ESTIMATE_PRS)
}

pub fn note_text(code: &str) -> Option<&'static str> {
    match code {
        NOTE_TURNED_OFF => Some("turned off"),
        NOTE_BUDGET_LOW => Some("skipped: GitHub budget low"),
        NOTE_NO_LOGIN => Some("no `gh` login"),
        NOTE_RATE_LIMITED => Some("stopped at a GitHub rate limit; Read again later"),
        NOTE_GITHUB_ERROR => Some("GitHub could not be read; Read again later"),
        _ => None,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    pub created: usize,
    pub changed: usize,
    pub learned: usize,
}

impl Applied {
    pub fn count(&self) -> usize {
        self.created + self.changed + self.learned
    }

    pub fn wrote(&self) -> bool {
        self.count() > 0
    }
}

#[derive(Debug, Clone)]
pub struct Read {
    result: StepResult,
    note: Option<&'static str>,
    took_ms: u64,
    proposed: Vec<MemoryEntry>,
    viewer_downs: Vec<FeedbackEvent>,
    authors: Authors,
    replies: Option<Vec<ReplyThread>>,
}

impl Read {
    pub fn turned_off() -> Self {
        Self::stopped(StepResult::Skipped, NOTE_TURNED_OFF, Instant::now())
    }

    fn stopped(result: StepResult, note: &'static str, started: Instant) -> Self {
        Self {
            result,
            note: Some(note),
            took_ms: elapsed(started),
            proposed: Vec::new(),
            viewer_downs: Vec::new(),
            authors: Authors::default(),
            replies: None,
        }
    }

    pub fn result(&self) -> &StepResult {
        &self.result
    }

    pub fn note(&self) -> Option<&'static str> {
        self.note
    }

    pub fn proposed(&self) -> &[MemoryEntry] {
        &self.proposed
    }

    pub fn condense(&self, run: &SetupRun<'_>, run_id: &str) -> Option<Condensed> {
        self.replies
            .as_deref()
            .map(|threads| condense(run, threads, run_id))
    }

    pub fn proposes(&self) -> bool {
        !self.proposed.is_empty() || !self.viewer_downs.is_empty()
    }

    pub fn failure(&self) -> Option<&'static str> {
        match self.result {
            StepResult::Done | StepResult::Unchanged => None,
            _ => self.note.and_then(note_text),
        }
    }

    pub fn row(&self, wrote: bool) -> ActivityStep {
        let result = match self.result {
            StepResult::Done if !wrote => StepResult::Unchanged,
            ref other => other.clone(),
        };
        ActivityStep {
            wrote: if wrote {
                vec![crate::activity::MEMORY_SUBJECT.to_string()]
            } else {
                Vec::new()
            },
            took_ms: self.took_ms,
            note: self.note.map(str::to_string),
            ..ActivityStep::new(STEP_GITHUB_FEEDBACK, None, result)
        }
    }

    pub fn apply(
        &self,
        entries: &mut Vec<MemoryEntry>,
        store: &ArtifactStore,
        request: &SetupRequest,
    ) -> Applied {
        let votes = apply_votes(entries, self.proposed.clone());
        let mut applied = Applied {
            created: votes.created.len(),
            changed: votes.changed,
            learned: 0,
        };
        if self.viewer_downs.is_empty() {
            return applied;
        }
        let mut events = collect_feedback(store, &request.owner, &request.repo, &self.authors);
        let held: HashSet<String> = events
            .iter()
            .filter_map(|event| event.disposition.as_ref().map(|facts| facts.key.clone()))
            .collect();
        events.extend(
            self.viewer_downs
                .iter()
                .filter(|event| {
                    event
                        .disposition
                        .as_ref()
                        .is_none_or(|facts| !held.contains(&facts.key))
                })
                .cloned(),
        );
        let outcome = apply_rule(
            entries,
            &rule_input(&events),
            &er_core::clock::now_rfc3339(),
        );
        applied.learned = outcome.created.len() + outcome.changed;
        applied
    }
}

fn elapsed(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn stop_note(error: &GhError) -> (StepResult, &'static str) {
    match error {
        GhError::Unauthenticated { .. } | GhError::NotInstalled => {
            (StepResult::Skipped, NOTE_NO_LOGIN)
        }
        GhError::RateLimited { .. } => (StepResult::Failed, NOTE_RATE_LIMITED),
        _ => (StepResult::Failed, NOTE_GITHUB_ERROR),
    }
}

pub fn read(run: &SetupRun<'_>, run_id: &str) -> Read {
    let started = Instant::now();
    let request = run.request;
    let prs = run.config.repo_setup.feedback_prs();
    let wanted = estimate(prs) as u64;
    if let Some((left, _)) = (run.github_left)() {
        if left < BUDGET_MARGIN * wanted {
            status(
                run.log,
                format!(
                    "setup: GitHub feedback skipped: {left} GraphQL points left, it needs about {wanted}"
                ),
            );
            return Read::stopped(StepResult::Skipped, NOTE_BUDGET_LOW, started);
        }
    }
    let viewer = match run.github.viewer_login(Some(&request.repo_root)) {
        Ok(viewer) => viewer,
        Err(error) => return gave_up(run, &error, started),
    };
    let authors = Authors {
        bot_logins: run.config.pr_bot.logins.clone(),
        viewer: Some(viewer),
    };
    let listed = match run.github.pr_list(&request.owner, &request.repo, prs) {
        Ok(listed) => listed,
        Err(error) => return gave_up(run, &error, started),
    };
    status(
        run.log,
        format!(
            "setup: reading GitHub feedback from {} closed pull requests",
            listed.len()
        ),
    );
    let mut scrape = Scrape::new(run, &authors);
    for pr in &listed {
        if run.handle.is_cancelled() || scrape.stopped.is_some() {
            break;
        }
        scrape.pull_request(pr);
    }
    scrape.voters();
    let harvest = scrape.harvest;
    let (result, note) = match &scrape.stopped {
        Some(error) => {
            status(
                run.log,
                format!("setup: GitHub feedback stopped early: {error}"),
            );
            let (_, note) = stop_note(error);
            (StepResult::Failed, Some(note))
        }
        None => (StepResult::Done, None),
    };
    let found = signals(&harvest, &authors);
    let now = er_core::clock::now_rfc3339();
    let proposed = vote_rule(&found, run_id, &now);
    status(
        run.log,
        format!(
            "setup: GitHub feedback read {} pull requests, {} er comments, {} entries proposed",
            harvest.len(),
            found.len(),
            proposed.len()
        ),
    );
    Read {
        result,
        note,
        took_ms: elapsed(started),
        proposed,
        viewer_downs: viewer_downs(&harvest, &authors),
        replies: run
            .config
            .repo_setup
            .github_feedback_agent_pass
            .then(|| reply_threads(&harvest, &authors)),
        authors,
    }
}

fn gave_up(run: &SetupRun<'_>, error: &GhError, started: Instant) -> Read {
    status(
        run.log,
        format!("setup: GitHub feedback was not read: {error}"),
    );
    let (result, note) = stop_note(error);
    Read::stopped(result, note, started)
}

struct Scrape<'r, 'a> {
    run: &'r SetupRun<'a>,
    authors: &'r Authors,
    harvest: Vec<HarvestPr>,
    nodes: HashMap<u64, String>,
    file_reads: usize,
    stopped: Option<GhError>,
}

impl<'r, 'a> Scrape<'r, 'a> {
    fn new(run: &'r SetupRun<'a>, authors: &'r Authors) -> Self {
        Self {
            run,
            authors,
            harvest: Vec::new(),
            nodes: HashMap::new(),
            file_reads: 0,
            stopped: None,
        }
    }

    fn stop(&mut self, error: GhError) {
        if matches!(
            error,
            GhError::RateLimited { .. } | GhError::Unauthenticated { .. } | GhError::NotInstalled
        ) {
            self.stopped = Some(error);
        } else {
            status(
                self.run.log,
                format!("setup: a GitHub feedback read was left out: {error}"),
            );
        }
    }

    fn pull_request(&mut self, pr: &FeedbackPr) {
        let request = self.run.request;
        let read = self
            .run
            .github
            .pr_feedback(&request.owner, &request.repo, pr.number);
        let feedback = match read {
            Ok(feedback) => feedback,
            Err(error) => return self.stop(error),
        };
        let held = self.harvest_pr(pr, feedback);
        self.harvest.push(held);
    }

    fn harvest_pr(&mut self, pr: &FeedbackPr, feedback: PrFeedback) -> HarvestPr {
        let PrFeedback {
            threads,
            reviews,
            comments,
            ..
        } = feedback;
        let mut fallback: Option<bool> = None;
        let mut reads = 0;
        let mut held = Vec::new();
        for thread in threads {
            let mut harvested = Self::thread(thread.clone());
            let Some(root) = harvested.comments.first() else {
                continue;
            };
            if let Attribution::ErFinding(_) = attribute(&root.author, &root.body, self.authors) {
                if let Some(node) = er_root_node(&thread, root, self.authors) {
                    self.nodes.insert(root.id, node);
                }
                harvested.suggestion_applied =
                    self.suggestion(pr, &harvested, &mut reads, &mut fallback);
            }
            held.push(harvested);
        }
        HarvestPr {
            number: pr.number,
            author: pr.author.clone().unwrap_or_default(),
            threads: held,
            reviews: reviews.into_iter().map(review).collect(),
            issue_comments: comments.into_iter().filter_map(comment).collect(),
        }
    }

    fn thread(thread: FeedbackThread) -> HarvestThread {
        let mut comments: Vec<HarvestComment> =
            thread.comments.into_iter().filter_map(comment).collect();
        comments.sort_by_key(|comment| comment.reply_to.is_some());
        HarvestThread {
            path: thread.path,
            line: thread.line.or(thread.original_line),
            resolved: thread.resolved,
            outdated: thread.outdated,
            resolved_by: thread.resolved_by,
            suggestion_applied: false,
            comments,
        }
    }

    fn suggestion(
        &mut self,
        pr: &FeedbackPr,
        thread: &HarvestThread,
        reads: &mut usize,
        fallback: &mut Option<bool>,
    ) -> bool {
        let Some(root) = thread.comments.first() else {
            return false;
        };
        if !thread.resolved || thread.outdated || !root.body.contains("```suggestion") {
            return false;
        }
        let Some(oid) = pr.merge_commit_oid.as_deref() else {
            return false;
        };
        let request = self.run.request;
        if *reads < MAX_FILE_READS_PER_PR && self.file_reads < MAX_FILE_READS_PER_RUN {
            *reads += 1;
            self.file_reads += 1;
            let slug = format!("{}/{}", request.owner, request.repo);
            match self
                .run
                .github
                .file_at_ref(&slug, &thread.path, oid, MAX_FILE_BYTES)
            {
                Ok(bytes) => {
                    return suggestion_applied(
                        &root.body,
                        &String::from_utf8_lossy(&bytes),
                        thread.line,
                    )
                }
                Err(error @ GhError::RateLimited { .. }) => {
                    self.stop(error);
                    return false;
                }
                Err(_) => {}
            }
        }
        *fallback.get_or_insert_with(|| self.applied_by_commit(pr.number))
    }

    fn applied_by_commit(&mut self, number: u64) -> bool {
        let request = self.run.request;
        match self
            .run
            .github
            .commits_remote(&request.owner, &request.repo, number, COMMITS_LIMIT)
        {
            Ok(commits) => commits.iter().any(|commit| {
                commit
                    .subject
                    .trim()
                    .to_ascii_lowercase()
                    .starts_with(APPLY_SUGGESTION)
            }),
            Err(error) => {
                self.stop(error);
                false
            }
        }
    }

    fn voters(&mut self) {
        if self.stopped.is_some() || self.nodes.is_empty() {
            return;
        }
        let mut ids: Vec<String> = self.nodes.values().cloned().collect();
        ids.sort();
        let voters = match self.run.github.reactors(&ids) {
            Ok(voters) => voters,
            Err(error) => return self.stop(error),
        };
        let by_id: HashMap<u64, CommentVoters> =
            voters.into_iter().map(|held| (held.id, held)).collect();
        for root in self
            .harvest
            .iter_mut()
            .flat_map(|pr| pr.threads.iter_mut())
            .filter_map(|thread| thread.comments.first_mut())
        {
            if let Some(held) = by_id.get(&root.id) {
                root.reactions = held
                    .voters
                    .iter()
                    .map(|voter| Reaction {
                        login: voter.login.clone(),
                        vote: match voter.vote {
                            er_github::Vote::Up => Vote::Up,
                            er_github::Vote::Down => Vote::Down,
                        },
                    })
                    .collect();
            }
        }
    }
}

fn er_root_node(
    thread: &FeedbackThread,
    root: &HarvestComment,
    authors: &Authors,
) -> Option<String> {
    let raw = thread
        .comments
        .iter()
        .find(|comment| comment.id == Some(root.id))?;
    let own = u32::from(raw.viewer_up) + u32::from(raw.viewer_down);
    let others = (raw.votes_up + raw.votes_down).saturating_sub(own);
    (others > 0 && !raw.node_id.is_empty() && authors.viewer.is_some()).then(|| raw.node_id.clone())
}

fn author(login: Option<String>, is_bot: bool) -> Author {
    let named = Author::named(&login.unwrap_or_default());
    Author {
        is_bot: is_bot || named.is_bot,
        ..named
    }
}

fn comment(raw: FeedbackComment) -> Option<HarvestComment> {
    let viewer_vote = if raw.viewer_down {
        Some(Vote::Down)
    } else if raw.viewer_up {
        Some(Vote::Up)
    } else {
        None
    };
    Some(HarvestComment {
        id: raw.id?,
        author: author(raw.author, raw.author_is_bot),
        association: raw.author_association,
        body: raw.body,
        reply_to: raw.reply_to,
        created_at: raw.created_at,
        reactions: Vec::new(),
        viewer_vote,
    })
}

fn review(raw: FeedbackReview) -> HarvestReview {
    HarvestReview {
        author: author(raw.author, raw.author_is_bot),
        association: raw.author_association,
    }
}

fn capped(text: &str) -> String {
    text.chars().take(FEEDBACK_FIELD_MAX_CHARS).collect()
}

fn viewer_downs(harvest: &[HarvestPr], authors: &Authors) -> Vec<FeedbackEvent> {
    let mut events = Vec::new();
    for pr in harvest {
        for thread in &pr.threads {
            let Some(root) = thread.comments.first() else {
                continue;
            };
            if root.viewer_vote != Some(Vote::Down) {
                continue;
            }
            let Attribution::ErFinding(marker) = attribute(&root.author, &root.body, authors)
            else {
                continue;
            };
            let id = format!("gh-{}", root.id);
            events.push(FeedbackEvent {
                kind: FeedbackKind::Dismissed,
                trust: Trust::Local,
                scope: FeedbackScope::Pr { number: pr.number },
                subject: FeedbackSubject::Comment { id: capped(&id) },
                repeat_key: capped(&marker.key),
                file: capped(&thread.path),
                excerpt: excerpt(&comment_title(&root.body)),
                reason: None,
                disposition: Some(DispositionFacts {
                    kind: DispositionKind::DoesNotMatter,
                    key: capped(&format!("{VIEWER_VOTE_KEY_PREFIX}{id}")),
                    diff_hash: String::new(),
                    lens: capped(marker.lens.as_deref().unwrap_or_default()),
                    category: capped(marker.category.as_deref().unwrap_or_default()),
                }),
                author: None,
                root_author: None,
                at: capped(&root.created_at),
            });
        }
    }
    events
}

#[cfg(test)]
mod tests;
