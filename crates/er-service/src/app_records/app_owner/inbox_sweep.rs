//! The owner's inbox writes: the sweep after a PR-list refresh, the GitHub
//! notifications it takes in, the filing of finished background tasks, and
//! the native notifications they raise. Each write saves the inbox and then
//! publishes. The owner decides what to notify, by the kind's prefs and the
//! seen set; the desktop's notifier shows it.

use std::collections::{HashMap, HashSet};

use er_engine::config::InboxConfig;

use super::{lock, AppOwner};
use crate::app_records::inbox::{
    self, inbox_item_from_notification, inbox_items_from_pr_transition, is_review_edge_kind,
    InboxItem, InboxNotification, InboxTarget, NotificationInboxCtx, ObservedCiState,
    ObservedPrState, PrInboxView, PrTransitionCtx,
};
use crate::app_records::projects::{self, ProjectRecord};

#[cfg(test)]
mod tests;

/// What [`AppOwner::set_notifier`] takes: shows one item, and answers
/// whether it was shown.
pub type Notifier = dyn Fn(&InboxItem) -> bool + Send + Sync;

/// The desktop revision bumps a sweep owes, by their profile-log reason.
pub type SweepBumps = Vec<&'static str>;

/// One background task as the inbox files it.
struct InboxTask<'a> {
    id: &'a str,
    kind: &'a str,
    status: &'a str,
    target_label: &'a str,
    label: &'a str,
    error: Option<&'a str>,
}

impl AppOwner {
    /// Has `notify` show each item the owner decides to notify. The first
    /// call wins; until then nothing is shown and nothing is marked.
    pub fn set_notifier(&self, notify: impl Fn(&InboxItem) -> bool + Send + Sync + 'static) {
        let _ = self.notifier.set(Box::new(notify));
    }

    /// What one inbox item targets; none for an id the inbox does not hold.
    pub fn inbox_target(&self, id: &str) -> Option<InboxTarget> {
        let inbox = lock(&self.inbox);
        let item = inbox.items.iter().find(|item| item.id == id);
        item.map(|item| item.target.clone())
    }

    /// Shows each held item that `prefs` notifies and the seen set does not
    /// hold, such as the ones a sweep added before the notifier could show.
    pub fn flush_notifications(&self, prefs: &InboxConfig) {
        let pending: Vec<InboxItem> = lock(&self.inbox)
            .items
            .iter()
            .filter(|item| prefs.notifies(&item.kind))
            .cloned()
            .collect();
        for item in &pending {
            self.notify(prefs, item);
        }
    }

    /// Shows `item` once: only when `prefs` notifies its kind and the seen
    /// set does not hold it, and marks it seen only when it was shown.
    fn notify(&self, prefs: &InboxConfig, item: &InboxItem) {
        if !prefs.notifies(&item.kind) {
            return;
        }
        let mut inbox = lock(&self.inbox);
        if inbox.notified_item_ids.contains(&item.id) {
            return;
        }
        let shown = self.notifier.get().is_some_and(|notify| notify(item));
        if shown {
            inbox.notified_item_ids.insert(item.id.clone());
        } else {
            log::debug!("native notification not delivered for {}", item.id);
        }
    }

    /// Files each finished task in the inbox, under its target's project,
    /// then saves and publishes. Answers whether it filed any.
    pub fn file_tasks(&self, prefs: &InboxConfig, tasks: &[er_protocol::TaskJob]) -> bool {
        let rows = tasks.iter().map(|task| {
            let row = InboxTask {
                id: &task.id,
                kind: &task.kind,
                status: &task.status,
                target_label: &task.target_label,
                label: &task.label,
                error: task.error.as_deref(),
            };
            let target = InboxTarget {
                project_id: projects::resolve_project_id_for_inbox(
                    None,
                    Some(task.repo_root.as_str()),
                    task.remote_repo.as_deref(),
                ),
                repo_root: Some(task.repo_root.clone()),
                remote: task.remote_repo.clone(),
                pr_number: task.pr_number,
                branch: Some(task.branch_label.clone()),
                url: None,
            };
            (row, target)
        });
        self.file_in_inbox(prefs, rows)
    }

    fn file_in_inbox<'a>(
        &self,
        prefs: &InboxConfig,
        tasks: impl Iterator<Item = (InboxTask<'a>, InboxTarget)>,
    ) -> bool {
        let now = inbox::now_epoch_ms();
        let mut just_added: Vec<InboxItem> = Vec::new();
        {
            let mut inbox = lock(&self.inbox);
            for (task, target) in tasks {
                let failure = |fallback: &str| task.error.unwrap_or(fallback).to_string();
                let (kind, severity, title, body) = match task.status {
                    "done" if task.kind == "triage" => (
                        "ai_triage_done".to_string(),
                        "success".to_string(),
                        format!("Triage completed ({})", task.target_label),
                        task.label.to_string(),
                    ),
                    "done" => (
                        "ai_review_done".to_string(),
                        "success".to_string(),
                        format!("AI review completed ({})", task.target_label),
                        task.label.to_string(),
                    ),
                    "failed" if task.kind == "triage" => (
                        "ai_triage_failed".to_string(),
                        "error".to_string(),
                        format!("Triage failed ({})", task.target_label),
                        failure("Triage failed"),
                    ),
                    "failed" => (
                        "ai_review_failed".to_string(),
                        "error".to_string(),
                        format!("AI review failed ({})", task.target_label),
                        failure("Review failed"),
                    ),
                    _ => continue,
                };
                if !prefs.stores(&kind) {
                    continue;
                }
                let item = InboxItem {
                    id: format!("inbox-ai-{}-{}", task.id, task.status),
                    kind,
                    severity,
                    title,
                    body,
                    source: "ai".to_string(),
                    target,
                    created_at_ms: now,
                    read_at_ms: None,
                    dedupe_key: format!("ai:{}:{}", task.id, task.status),
                };
                if inbox.add_item(item.clone()) {
                    just_added.push(item);
                }
            }
        }
        for item in &just_added {
            self.notify(prefs, item);
        }
        let filed = !just_added.is_empty();
        if filed {
            inbox::save_inbox_state(&self.inbox);
            self.publish();
        }
        filed
    }

    /// Runs the inbox over the PR cache after a PR-list refresh, or files the
    /// refresh's failure for `refresh_failed_remote`, then saves and
    /// publishes. Answers the desktop revision bumps it owes.
    pub fn sweep_inbox(
        &self,
        prefs: &InboxConfig,
        refresh_failed_remote: Option<String>,
    ) -> SweepBumps {
        let bumps = self.sweep(prefs, refresh_failed_remote);
        self.publish();
        bumps
    }

    fn sweep(&self, prefs: &InboxConfig, refresh_failed_remote: Option<String>) -> SweepBumps {
        let now = inbox::now_epoch_ms();
        lock(&self.inbox).last_refresh_ms = now;
        let gh_user = lock(&self.gh_user).clone();
        let Some(gh_user) = gh_user else {
            let Some(remote) = refresh_failed_remote else {
                return Vec::new();
            };
            let mut inbox = lock(&self.inbox);
            let last = inbox.refresh_error_at_ms.get(&remote).copied().unwrap_or(0);
            if now.saturating_sub(last) >= inbox::REFRESH_ERROR_TTL_MS {
                if prefs.stores("github_refresh_failed") {
                    let _ = inbox.add_item(refresh_failed_item(&remote, now, None));
                }
                inbox.refresh_error_at_ms.insert(remote, now);
            }
            drop(inbox);
            inbox::save_inbox_state(&self.inbox);
            return vec!["inbox_refresh_failed"];
        };

        let mut project_by_remote: HashMap<String, ProjectRecord> = HashMap::new();
        for p in projects::load().projects {
            if let Some(remote) = p.remote.clone() {
                project_by_remote.insert(remote, p);
            }
        }
        let cache = lock(&self.pr_cache).clone();

        let mut new_items: Vec<InboxItem> = Vec::new();
        let mut ci_work: Vec<(String, String, u64, String, String, String)> = Vec::new();
        let mut inbox = lock(&self.inbox);

        let should_ingest_notifications = refresh_failed_remote.is_none();
        if let Some(remote) = refresh_failed_remote {
            let last = inbox.refresh_error_at_ms.get(&remote).copied().unwrap_or(0);
            if now.saturating_sub(last) >= inbox::REFRESH_ERROR_TTL_MS {
                let project = project_by_remote.get(&remote);
                new_items.push(refresh_failed_item(&remote, now, project));
                inbox.refresh_error_at_ms.insert(remote, now);
            }
        }

        for (remote, prs) in cache {
            for pr in prs {
                let key = format!("{remote}#{}", pr.number);
                let requested_reviewers = pr.reviewers.clone();
                let is_my_pr = pr.author == gh_user;
                let prev = inbox.observed_pr.get(&key).cloned();

                if prev.is_some() {
                    let view = PrInboxView {
                        number: pr.number,
                        title: pr.title.clone(),
                        head_ref: pr.head_ref.clone(),
                        state: pr.state.clone(),
                        author: pr.author.clone(),
                        requested_reviewers: requested_reviewers.clone(),
                        review_decision: pr.review_decision.clone(),
                        latest_reviewer_states: pr.latest_reviewer_states.clone(),
                    };
                    let project = project_by_remote.get(&remote);
                    let ctx = PrTransitionCtx {
                        remote: &remote,
                        gh_user: &gh_user,
                        now_ms: now,
                        project_id: project.map(|p| p.id.clone()),
                        repo_root: project.map(|p| p.root_path.clone()),
                    };
                    new_items.extend(inbox_items_from_pr_transition(prev.as_ref(), &view, &ctx));
                }

                if is_my_pr && pr.state == "OPEN" {
                    let ci_key = format!("{remote}#{}", pr.number);
                    let should_fetch_ci = inbox
                        .ci_state
                        .get(&ci_key)
                        .map(|c| now.saturating_sub(c.fetched_at_ms) >= inbox::CI_TTL_MS)
                        .unwrap_or(true);
                    if should_fetch_ci {
                        if let Some((owner, repo_name)) = remote.split_once('/') {
                            ci_work.push((
                                remote.clone(),
                                owner.to_string(),
                                pr.number,
                                repo_name.to_string(),
                                pr.title.clone(),
                                pr.head_ref.clone(),
                            ));
                        }
                    }
                }

                inbox.observed_pr.insert(
                    key,
                    ObservedPrState {
                        review_decision: pr.review_decision.clone(),
                        requested_reviewers,
                        pr_state: pr.state.clone(),
                        is_my_pr,
                        check_state: prev.as_ref().and_then(|p| p.check_state.clone()),
                        failing_checks: prev
                            .as_ref()
                            .map(|p| p.failing_checks.clone())
                            .unwrap_or_default(),
                        head_oid: pr.head_oid.clone(),
                        latest_reviewer_states: inbox::merge_reviewer_states(
                            prev.as_ref(),
                            pr.latest_reviewer_states.clone(),
                        ),
                    },
                );
            }
        }
        drop(inbox);

        for (remote, owner, pr_number, repo_name, pr_title, head_ref) in ci_work {
            let checks = er_engine::github::gh_pr_checks_remote(&owner, &repo_name, pr_number)
                .unwrap_or_default();
            let (state_name, failing_checks) = normalize_check_state(&checks);
            let ci_key = format!("{remote}#{pr_number}");
            let mut inbox = lock(&self.inbox);
            let prev = inbox.ci_state.get(&ci_key).cloned();
            let prev_state = prev
                .as_ref()
                .map(|c| c.check_state.as_str())
                .unwrap_or("unknown");
            if state_name == "failure" && prev_state != "failure" {
                let body = if failing_checks.is_empty() {
                    pr_title.clone()
                } else {
                    format!("{pr_title} — failing: {}", failing_checks.join(", "))
                };
                new_items.push(InboxItem {
                    id: format!("inbox-ci-failed-{remote}-{pr_number}-{now}"),
                    kind: "ci_failed".to_string(),
                    severity: "warning".to_string(),
                    title: format!("CI failed on PR #{pr_number}"),
                    body,
                    source: "github".to_string(),
                    target: InboxTarget {
                        project_id: project_by_remote.get(&remote).map(|p| p.id.clone()),
                        repo_root: project_by_remote.get(&remote).map(|p| p.root_path.clone()),
                        remote: Some(remote.clone()),
                        pr_number: Some(pr_number),
                        branch: Some(head_ref.clone()),
                        url: None,
                    },
                    created_at_ms: now,
                    read_at_ms: None,
                    dedupe_key: format!("github:{remote}:{pr_number}:ci_failed"),
                });
            }
            inbox.ci_state.insert(
                ci_key.clone(),
                ObservedCiState {
                    fetched_at_ms: now,
                    check_state: state_name.clone(),
                    failing_checks: failing_checks.clone(),
                },
            );
            if let Some(pr_state) = inbox.observed_pr.get_mut(&ci_key) {
                pr_state.check_state = Some(state_name);
                pr_state.failing_checks = failing_checks;
            }
        }

        let skip_review_prs: HashSet<(String, u64)> = new_items
            .iter()
            .filter(|i| is_review_edge_kind(&i.kind))
            .filter_map(|i| Some((i.target.remote.clone()?, i.target.pr_number?)))
            .collect();

        let mut just_added: Vec<InboxItem> = Vec::new();
        {
            let mut inbox = lock(&self.inbox);
            for item in new_items {
                if !prefs.stores(&item.kind) {
                    continue;
                }
                if inbox.add_item(item.clone()) {
                    just_added.push(item);
                }
            }
        }
        for item in &just_added {
            self.notify(prefs, item);
        }
        inbox::save_inbox_state(&self.inbox);
        let mut bumps = Vec::new();
        if !just_added.is_empty() {
            bumps.push("inbox_items");
        }
        if should_ingest_notifications
            && self.ingest_github_notifications(&project_by_remote, &skip_review_prs, now, prefs)
        {
            bumps.push("inbox_notifications");
        }
        bumps
    }

    /// Files the GitHub notifications of the projects' remotes. Answers
    /// whether it added an item.
    fn ingest_github_notifications(
        &self,
        project_by_remote: &HashMap<String, ProjectRecord>,
        skip_review_prs: &HashSet<(String, u64)>,
        now: u64,
        prefs: &InboxConfig,
    ) -> bool {
        let notes = match er_engine::github::gh_list_participating_notifications() {
            Ok(n) => n,
            Err(e) => {
                log::error!("[inbox] GitHub notifications unavailable: {e}");
                return false;
            }
        };
        let allowed_remotes: HashSet<String> = project_by_remote
            .keys()
            .map(|r| projects::normalize_remote_slug(r))
            .collect();
        let mut remembered_any = false;
        let mut just_added: Vec<InboxItem> = Vec::new();
        {
            let mut inbox = lock(&self.inbox);
            for gh_note in notes {
                if inbox.has_seen_notification(&gh_note.id, &gh_note.updated_at) {
                    continue;
                }
                let remote = projects::normalize_remote_slug(&gh_note.repository.full_name);
                if !allowed_remotes.contains(&remote) {
                    continue;
                }
                let project = project_by_remote.get(&remote).or_else(|| {
                    project_by_remote.iter().find_map(|(key, p)| {
                        if projects::normalize_remote_slug(key) == remote {
                            Some(p)
                        } else {
                            None
                        }
                    })
                });
                let note = InboxNotification {
                    id: gh_note.id.clone(),
                    reason: gh_note.reason,
                    title: gh_note.subject.title,
                    remote,
                    pr_number: er_engine::github::pr_number_from_notification_url(
                        &gh_note.subject.url,
                    ),
                    subject_type: gh_note.subject.subject_type,
                };
                let ctx = NotificationInboxCtx {
                    now_ms: now,
                    allowed_remotes: &allowed_remotes,
                    project_id: project.map(|p| p.id.clone()),
                    repo_root: project.map(|p| p.root_path.clone()),
                    skip_review_prs,
                };
                if let Some(item) = inbox_item_from_notification(&note, &ctx) {
                    inbox.remember_notification(&gh_note.id, &gh_note.updated_at);
                    remembered_any = true;
                    if prefs.stores(&item.kind) && inbox.add_item(item.clone()) {
                        just_added.push(item);
                    }
                } else if inbox::should_remember_skipped_author(&note, skip_review_prs) {
                    inbox.remember_notification(&gh_note.id, &gh_note.updated_at);
                    remembered_any = true;
                }
            }
        }
        for item in &just_added {
            self.notify(prefs, item);
        }
        let emitted_any = !just_added.is_empty();
        if emitted_any || remembered_any {
            inbox::save_inbox_state(&self.inbox);
        }
        emitted_any
    }
}

/// The item a failed refresh of `remote` files, under `project` when one
/// holds the remote.
fn refresh_failed_item(remote: &str, now: u64, project: Option<&ProjectRecord>) -> InboxItem {
    InboxItem {
        id: format!("inbox-gh-refresh-failed-{remote}-{now}"),
        kind: "github_refresh_failed".to_string(),
        severity: "info".to_string(),
        title: format!("GitHub refresh failed for {remote}"),
        body: "Could not refresh PR data; using stale cache.".to_string(),
        source: "github".to_string(),
        target: InboxTarget {
            project_id: project.map(|p| p.id.clone()),
            repo_root: project.map(|p| p.root_path.clone()),
            remote: Some(remote.to_string()),
            pr_number: None,
            branch: None,
            url: None,
        },
        created_at_ms: now,
        read_at_ms: None,
        dedupe_key: format!("github:{remote}:refresh_failed"),
    }
}

fn normalize_check_state(checks: &[er_engine::github::CheckRun]) -> (String, Vec<String>) {
    if checks.is_empty() {
        return ("unknown".to_string(), Vec::new());
    }
    let mut has_pending = false;
    let mut failing = Vec::new();
    for c in checks {
        let status = c.status.to_ascii_uppercase();
        let conclusion = c.conclusion.as_str().to_ascii_uppercase();
        if status == "PENDING" || status == "IN_PROGRESS" || status == "QUEUED" {
            has_pending = true;
        }
        if conclusion == "FAILURE" || conclusion == "TIMED_OUT" || conclusion == "CANCELLED" {
            failing.push(c.name.clone());
        }
    }
    if !failing.is_empty() {
        ("failure".to_string(), failing)
    } else if has_pending {
        ("pending".to_string(), Vec::new())
    } else {
        ("success".to_string(), Vec::new())
    }
}
