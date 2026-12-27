//! The owner's inbox writes: the sweep after a PR-list refresh, the GitHub
//! notifications it takes in, the filing of finished background tasks, and
//! the native notifications they raise. Each write saves the inbox and then
//! publishes. The owner decides what to notify, by the kind's prefs and the
//! seen set; the desktop's notifier shows it.

use std::collections::{HashMap, HashSet};

use er_core::config::InboxConfig;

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

struct InboxTask<'a> {
    id: &'a str,
    kind: &'a str,
    status: &'a str,
    target_label: &'a str,
    label: &'a str,
    error: Option<&'a str>,
}

impl AppOwner {
    /// Has `notify` show each item the owner decides to notify. It runs under
    /// the inbox lock, so the seen-set check and the mark are one step, and it
    /// must not call back into the owner. The first call wins; until then
    /// nothing is shown and nothing is marked.
    pub fn set_notifier(&self, notify: impl Fn(&InboxItem) -> bool + Send + Sync + 'static) {
        let _ = self.notifier.set(Box::new(notify));
    }

    pub fn inbox_target(&self, id: &str) -> Option<InboxTarget> {
        let inbox = lock(&self.inbox);
        let item = inbox.items.iter().find(|item| item.id == id);
        item.map(|item| item.target.clone())
    }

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
        let now = er_core::clock::now_epoch_ms();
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

    pub fn sweep_inbox(
        &self,
        github: &dyn er_github::GitHub,
        prefs: &InboxConfig,
        refresh_failed: Option<(String, String)>,
    ) -> SweepBumps {
        let bumps = self.sweep(github, prefs, refresh_failed);
        self.publish();
        bumps
    }

    fn sweep(
        &self,
        github: &dyn er_github::GitHub,
        prefs: &InboxConfig,
        refresh_failed: Option<(String, String)>,
    ) -> SweepBumps {
        let now = er_core::clock::now_epoch_ms();
        lock(&self.inbox).last_refresh_ms = now;
        let gh_user = lock(&self.gh_user).clone();
        let Some(gh_user) = gh_user else {
            let Some((remote, error)) = refresh_failed else {
                return Vec::new();
            };
            let mut inbox = lock(&self.inbox);
            let last = inbox.refresh_error_at_ms.get(&remote).copied().unwrap_or(0);
            if now.saturating_sub(last) >= inbox::REFRESH_ERROR_TTL_MS {
                if prefs.stores("github_refresh_failed") {
                    let _ = inbox.add_item(refresh_failed_item(&remote, &error, now, None));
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
        let mut ci_work: Vec<(RepoKey, CiPr)> = Vec::new();
        let mut inbox = lock(&self.inbox);

        let should_ingest_notifications = refresh_failed.is_none();
        if let Some((remote, error)) = refresh_failed {
            let last = inbox.refresh_error_at_ms.get(&remote).copied().unwrap_or(0);
            if now.saturating_sub(last) >= inbox::REFRESH_ERROR_TTL_MS {
                let project = project_by_remote.get(&remote);
                new_items.push(refresh_failed_item(&remote, &error, now, project));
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

                let head_moved = prev.as_ref().is_some_and(|p| p.head_oid != pr.head_oid);
                let should_fetch_ci = is_my_pr && pr.state == "OPEN" && {
                    let ci_key = format!("{remote}#{}", pr.number);
                    head_moved
                        || inbox
                            .ci_state
                            .get(&ci_key)
                            .map(|c| now.saturating_sub(c.fetched_at_ms) >= inbox::CI_TTL_MS)
                            .unwrap_or(true)
                };
                let owner_repo = remote.split_once('/').filter(|_| should_fetch_ci);
                if let Some((owner, repo_name)) = owner_repo {
                    ci_work.push((
                        (remote.clone(), owner.to_string(), repo_name.to_string()),
                        CiPr {
                            number: pr.number,
                            title: pr.title.clone(),
                            head_ref: pr.head_ref.clone(),
                            head_moved,
                        },
                    ));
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

        let mut ci_by_repo: Vec<(RepoKey, Vec<CiPr>)> = Vec::new();
        for (repo_key, pr) in ci_work {
            match ci_by_repo.iter_mut().find(|(key, _)| *key == repo_key) {
                Some((_, prs)) => prs.push(pr),
                None => ci_by_repo.push((repo_key, vec![pr])),
            }
        }
        for ((remote, owner, repo_name), prs) in ci_by_repo {
            let numbers: Vec<u64> = prs.iter().map(|pr| pr.number).collect();
            let rollups = match github.pr_check_rollups(&owner, &repo_name, &numbers) {
                Ok(rollups) => rollups,
                Err(er_github::GhError::RateLimited { .. }) => continue,
                Err(_) => {
                    let mut inbox = lock(&self.inbox);
                    for pr_number in numbers {
                        inbox
                            .ci_state
                            .entry(format!("{remote}#{pr_number}"))
                            .or_insert_with(|| ObservedCiState {
                                fetched_at_ms: now,
                                check_state: "unknown".to_string(),
                                failing_checks: Vec::new(),
                            })
                            .fetched_at_ms = now;
                    }
                    continue;
                }
            };
            for pr in prs {
                let CiPr {
                    number: pr_number,
                    title: pr_title,
                    head_ref,
                    head_moved,
                } = pr;
                let ci_key = format!("{remote}#{pr_number}");
                let rollup = rollups
                    .iter()
                    .find(|(number, _)| *number == pr_number)
                    .and_then(|(_, state)| state.as_deref());
                let state_name = rollup_state_name(rollup).to_string();
                let prev = lock(&self.inbox).ci_state.get(&ci_key).cloned();
                let prev_state = prev
                    .as_ref()
                    .map(|c| c.check_state.as_str())
                    .unwrap_or("unknown");
                let failing = state_name == "failure";
                let newly_failing = failing && prev_state != "failure";
                let prev_names = prev.map(|c| c.failing_checks).unwrap_or_default();
                let read_names = failing && (newly_failing || head_moved || prev_names.is_empty());
                let names = read_names.then(|| {
                    github
                        .pr_checks_remote(&owner, &repo_name, pr_number)
                        .map(|checks| normalize_check_state(&checks).1)
                });
                let names_missed = matches!(names, Some(Err(_)));
                let failing_checks = match names {
                    Some(names) => names.unwrap_or_default(),
                    None if failing => prev_names,
                    None => Vec::new(),
                };
                if newly_failing {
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
                        dedupe_key: format!("github:{remote}:{pr_number}:ci_failed:{now}"),
                    });
                }
                let mut inbox = lock(&self.inbox);
                inbox.ci_state.insert(
                    ci_key.clone(),
                    ObservedCiState {
                        fetched_at_ms: if names_missed { 0 } else { now },
                        check_state: state_name.clone(),
                        failing_checks: failing_checks.clone(),
                    },
                );
                if let Some(pr_state) = inbox.observed_pr.get_mut(&ci_key) {
                    pr_state.check_state = Some(state_name);
                    pr_state.failing_checks = failing_checks;
                }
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
            && self.ingest_github_notifications(
                github,
                &project_by_remote,
                &skip_review_prs,
                now,
                prefs,
            )
        {
            bumps.push("inbox_notifications");
        }
        bumps
    }

    fn ingest_github_notifications(
        &self,
        github: &dyn er_github::GitHub,
        project_by_remote: &HashMap<String, ProjectRecord>,
        skip_review_prs: &HashSet<(String, u64)>,
        now: u64,
        prefs: &InboxConfig,
    ) -> bool {
        let notes = match github.list_participating_notifications() {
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
                    let mut all = project_by_remote.iter();
                    let same = all.find(|(key, _)| projects::normalize_remote_slug(key) == remote);
                    same.map(|(_, p)| p)
                });
                let note = InboxNotification {
                    id: gh_note.id.clone(),
                    reason: gh_note.reason,
                    title: gh_note.subject.title,
                    remote,
                    pr_number: er_github::pr_number_from_notification_url(&gh_note.subject.url),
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

fn refresh_failed_item(
    remote: &str,
    error: &str,
    now: u64,
    project: Option<&ProjectRecord>,
) -> InboxItem {
    InboxItem {
        id: format!("inbox-gh-refresh-failed-{remote}-{now}"),
        kind: "github_refresh_failed".to_string(),
        severity: "info".to_string(),
        title: format!("GitHub refresh failed for {remote}"),
        body: format!("Could not refresh PR data; using stale cache. {error}")
            .trim_end()
            .to_string(),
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

type RepoKey = (String, String, String);
struct CiPr {
    number: u64,
    title: String,
    head_ref: String,
    head_moved: bool,
}

fn rollup_state_name(rollup: Option<&str>) -> &'static str {
    match rollup.map(str::to_ascii_uppercase).as_deref() {
        Some("SUCCESS") => "success",
        Some("FAILURE" | "ERROR") => "failure",
        Some("PENDING" | "EXPECTED") => "pending",
        _ => "unknown",
    }
}

fn normalize_check_state(checks: &[er_github::CheckRun]) -> (String, Vec<String>) {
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
