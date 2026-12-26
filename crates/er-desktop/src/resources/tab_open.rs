use super::content_routes;
use super::pr_open_freshness::{freshness_from_hint, open_hint, PrOpenHint};
use crate::state::DesktopState;
use er_service::app_records::app_owner::InboxOpenTarget;
use er_service::app_records::projects::{self, normalize_remote_slug};

fn find_project_id_for_remote(file: &projects::ProjectsFile, remote_slug: &str) -> Option<String> {
    let target = normalize_remote_slug(remote_slug);
    file.projects.iter().find_map(|p| {
        if p.root_path.is_empty() {
            return None;
        }
        p.remote
            .as_ref()
            .filter(|r| normalize_remote_slug(r) == target)
            .map(|_| p.id.clone())
    })
}

/// The local project for `remote`, which decides whether a PR URL opens as a
/// local review or a remote PR. It never picks an actor: the opened tab's own
/// descriptor does.
fn project_root_for_remote(remote: &str) -> String {
    let file = projects::load();
    find_project_id_for_remote(&file, remote)
        .and_then(|id| {
            file.projects
                .iter()
                .find(|project| project.id == id)
                .map(|project| project.root_path.clone())
        })
        .unwrap_or_default()
}

/// The desktop side of the service's open path. App-scoped records are
/// resolved here, where they live, so the actor's command carries the repo
/// root and the remote and the service never reads the store. The actor is
/// the one the opened tab keys, so the open and the tab's content meet there.
pub(crate) fn service_open(
    state: &DesktopState,
    target: er_service::OpenTarget,
    replace: Option<bool>,
) -> Result<(), String> {
    let tab = content_routes::pr_tab(&target)?;
    let reply = state
        .service
        .send_and_wait(
            &tab.workspace_key(),
            er_service::Command::OpenTarget {
                target,
                replace: replace.unwrap_or(false),
            },
        )
        .map_err(|error| error.to_string())?;
    // The open path answers with the opened target; the other replies belong
    // to the annotation commands.
    if let er_service::Reply::TargetOpened(_) = reply {}
    content_routes::open(state, tab, replace.unwrap_or(false))
}

pub(crate) fn service_open_pr_url(
    state: &DesktopState,
    url: String,
    replace: Option<bool>,
) -> Result<(), String> {
    let pr_ref = er_service::front_end::github::parse_github_pr_url(&url)
        .ok_or_else(|| format!("Not a valid GitHub PR URL: {url}"))?;
    let remote = format!("{}/{}", pr_ref.owner, pr_ref.repo);
    let repo_root = project_root_for_remote(&remote);
    service_open(
        state,
        er_service::OpenTarget::PrUrl { url, repo_root },
        replace,
    )
}

pub(crate) fn service_open_remote_pr(
    state: &DesktopState,
    owner: String,
    repo: String,
    number: u64,
    replace: Option<bool>,
) -> Result<(), String> {
    // A remote PR opens as a remote tab even when a project tracks its repo,
    // so it carries no local root.
    service_open(
        state,
        er_service::OpenTarget::RemotePr {
            owner,
            repo,
            number,
            repo_root: String::new(),
        },
        replace,
    )
}

pub(crate) fn service_open_pr_review(
    state: &DesktopState,
    project_id: String,
    pr_number: u64,
    replace: Option<bool>,
) -> Result<(), String> {
    let file = projects::load();
    let project = file
        .projects
        .iter()
        .find(|project| project.id == project_id);
    let repo_root = project
        .map(|project| project.root_path.clone())
        .unwrap_or_default();
    let remote = project
        .and_then(|project| project.remote.clone())
        .unwrap_or_default();
    service_open(
        state,
        er_service::OpenTarget::PrReview {
            project_id,
            remote,
            pr_number,
            repo_root,
        },
        replace,
    )
}

pub(crate) fn service_open_folder(state: &DesktopState, path: String) -> Result<(), String> {
    let _ = state
        .app_owner
        .auto_register(&*state.ports.github, &*state.ports.git, &path);
    content_routes::open(state, content_routes::working_tab(path), false)
}

/// The app registry warms its own cache through the ports.
pub(crate) fn prefetch_pr_open_impl(
    project_id: String,
    pr_number: u64,
    hint: PrOpenHint,
    state: &DesktopState,
) -> Result<(), String> {
    let file = projects::load();
    let Some(proj) = file.projects.iter().find(|p| p.id == project_id) else {
        return Ok(());
    };
    let command = er_service::AppCommand::PrefetchOpenTarget {
        repo_root: proj.root_path.clone(),
        project_id,
        pr_number,
        freshness: freshness_from_hint(&hint),
    };
    state
        .service
        .registry()
        .send(command)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub(crate) fn prefetch_remote_pr_open_impl(
    owner: String,
    repo: String,
    number: u64,
    state: &DesktopState,
) -> Result<(), String> {
    let command = er_service::AppCommand::PrefetchRemoteOpenTarget {
        owner,
        repo,
        number,
    };
    state
        .service
        .registry()
        .send(command)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

type PrefetchState = DesktopState;

pub(crate) fn prefetch_inbox_target(id: &str, state: &PrefetchState) -> Result<(), String> {
    let Some(target) = state.app_owner.inbox_target(id) else {
        return Ok(());
    };
    match state.app_owner.inbox_open_target(target) {
        Some(InboxOpenTarget::LocalPr {
            project_id,
            pr_number,
            hint: Some(pr),
        }) => prefetch_pr_open_impl(project_id, pr_number, open_hint(&pr), state),
        Some(InboxOpenTarget::RemotePr {
            owner,
            repo,
            number,
        }) => prefetch_remote_pr_open_impl(owner, repo, number, state),
        _ => Ok(()),
    }
}

const NO_INBOX_TARGET: &str =
    "Could not open notification target — add or select the project in Easy Review first";

/// `er_send`'s inbox open: the read, then the open a sidebar click takes. A
/// target no project holds is refused after the read has landed.
pub(crate) fn service_open_inbox_item(
    state: &DesktopState,
    id: &str,
    replace: bool,
) -> Result<(), String> {
    let read = state
        .app_owner
        .read_inbox_item(id, er_service::clock::now_epoch_ms())
        .map_err(|e| {
            log::error!("[inbox] command=open_inbox_item failed to lock inbox: {e}");
            e
        })?;
    match read.and_then(|t| state.app_owner.inbox_open_target(t)) {
        Some(target) => service_open_inbox_target(state, target, Some(replace)),
        None => Err(NO_INBOX_TARGET.into()),
    }
}

/// An inbox open through the same helpers as a sidebar click.
fn service_open_inbox_target(
    state: &DesktopState,
    target: InboxOpenTarget,
    replace: Option<bool>,
) -> Result<(), String> {
    match target {
        InboxOpenTarget::LocalPr {
            project_id,
            pr_number,
            ..
        } => service_open_pr_review(state, project_id, pr_number, replace),
        InboxOpenTarget::RemotePr {
            owner,
            repo,
            number,
        } => service_open_remote_pr(state, owner, repo, number, replace),
        InboxOpenTarget::Branch { project_id, branch } => {
            let tab = content_routes::branch_tab(&project_id, branch)?;
            content_routes::open(state, tab, replace.unwrap_or(false))
        }
    }
}

pub(crate) fn service_open_project_branch(
    state: &DesktopState,
    project_id: String,
    branch: String,
    replace: bool,
) -> Result<(), String> {
    let tab = content_routes::branch_tab(&project_id, branch)?;
    content_routes::open(state, tab, replace)?;
    state.app_owner.set_active_project(&project_id);
    Ok(())
}

pub(crate) fn service_set_active_project(state: &DesktopState, id: &str) -> Result<(), String> {
    let root = state.app_owner.project_root(id)?;
    content_routes::open(state, content_routes::working_tab(root), false)?;
    state.app_owner.set_active_project(id);
    Ok(())
}

pub(crate) fn service_new_tab(state: &DesktopState) -> Result<(), String> {
    let view = state.service.registry().tabs_view();
    let root = new_tab_root(&view, project_root_for_remote)
        .ok_or_else(|| "Failed to open new tab: no open tab names a repo".to_string())?;
    let tab = content_routes::working_tab(root);
    let command = er_service::AppCommand::NewTab { tab };
    state
        .service
        .registry()
        .send(command)
        .map(drop)
        .map_err(|e| e.to_string())
}

/// The root a new Working tab opens on: the active tab's. A remote PR has no
/// local root, so it takes the root of the project that tracks its repo, and
/// failing that the first open tab that has one.
fn new_tab_root(
    view: &er_service::TabsView,
    project_root: impl Fn(&str) -> String,
) -> Option<String> {
    use er_service::front_end::tabs_record::TabKind;

    let local = |tab: &crate::tabs::TabDescriptor| {
        (tab.kind != TabKind::RemotePr && !tab.repo_root.is_empty()).then(|| tab.repo_root.clone())
    };
    let active = &view.active_entry().or(view.tabs.first())?.descriptor;
    local(active)
        .or_else(|| {
            let (owner, repo) = active.pr_owner.as_ref().zip(active.pr_repo.as_ref())?;
            Some(project_root(&format!("{owner}/{repo}"))).filter(|root| !root.is_empty())
        })
        .or_else(|| view.tabs.iter().find_map(|tab| local(&tab.descriptor)))
}

#[cfg(test)]
mod tests {
    use er_service::test_support::{er_core, er_git, er_github, er_store};
    use std::sync::Arc;

    use super::*;
    use crate::tests::{review_flow_test_state, ReviewFlowTestDir};

    /// Both prefetch commands go to the app registry, which warms its caches
    /// through the service's ports.
    #[test]
    fn the_prefetch_commands_route_with_the_feature_on() {
        use er_github::FakeGitHub;
        use std::time::{Duration, Instant};

        let wait_for = |ready: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !ready() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            ready()
        };
        let dir = ReviewFlowTestDir::new();
        let Ok(tmp) = tempfile::tempdir() else {
            panic!("temp dir");
        };
        er_store::root::with_process_test_storage_root(tmp.path(), || {
            let hint = PrOpenHint {
                base_ref: "main".to_string(),
                head_ref: "feature".to_string(),
                head_oid: "head-1".to_string(),
                updated_at: "2026-11-15T00:00:00Z".to_string(),
                title: "T".to_string(),
                author: "octo".to_string(),
            };
            let github = Arc::new(
                FakeGitHub::default()
                    .with_pr_diff(Ok("diff --git a/y b/y\n".to_string()))
                    .with_pr_commits(Ok(Vec::new()))
                    .with_pr_head_oid_remote(Ok("head-1".to_string()))
                    .with_overview_remote(Ok(Some(er_core::pr_overview::PrOverviewData {
                        number: 7,
                        title: hint.title.clone(),
                        state: "OPEN".to_string(),
                        author: hint.author.clone(),
                        base_branch: hint.base_ref.clone(),
                        head_branch: hint.head_ref.clone(),
                        url: String::new(),
                        body: String::new(),
                        checks: Vec::new(),
                        reviewers: Vec::new(),
                    })))
                    .with_pr_diff_remote(Ok("diff --git a/x b/x\n".to_string()))
                    .with_commits_remote(Ok(Vec::new())),
            );
            let ports = er_github::Ports {
                git: Arc::new(
                    er_git::FakeGit::default().with_rev_parse_verify(Ok(Some("base".to_string()))),
                ),
                github: github.clone(),
            };
            let mut state = review_flow_test_state(&dir);
            let settings = dir.path().join("config.toml");
            state.service = crate::service::test_host(ports, settings, &state.app_owner);
            let project_id = state
                .app_owner
                .ensure_remote_project("acme/widgets")
                .expect("project");
            let repo_root = projects::load()
                .projects
                .iter()
                .find(|p| p.id == project_id)
                .map(|p| p.root_path.clone())
                .expect("the project is saved");

            prefetch_remote_pr_open_impl("acme".into(), "widgets".into(), 7, &state)
                .expect("remote prefetch");
            prefetch_pr_open_impl(project_id.clone(), 7, hint, &state).expect("local prefetch");

            let registry = state.service.registry();
            let key = er_core::pr_open_entry::PrOpenCacheKey {
                project_id: project_id.clone(),
                repo_root,
                pr_number: 7,
            };
            assert!(
                wait_for(&|| registry
                    .remote_pr_open_entry("acme", "widgets", 7)
                    .is_some()),
                "the remote prefetch did not reach the registry"
            );
            // Wait for the registry's save too, so it lands under this root.
            let saved = || {
                er_store::kinds::pr_open_cache::load_persisted_pr_open_cache()
                    .ok()
                    .flatten()
                    .is_some_and(|map| map.contains_key(&key))
            };
            assert!(
                wait_for(&saved),
                "the local prefetch did not reach the registry"
            );
            assert!(registry.pr_open_entry(&key).is_some());
            let calls = github.calls();
            for sent in ["pr_diff_remote", "overview_remote", "pr_diff", "pr_commits"] {
                assert!(
                    calls
                        .iter()
                        .any(|call| call.split('(').next() == Some(sent)),
                    "{sent} did not go through the port: {calls:?}"
                );
            }
        });
    }

    #[test]
    fn the_service_open_path_opens_through_the_actor() {
        let dir = ReviewFlowTestDir::new();
        let Ok(tmp) = tempfile::tempdir() else {
            panic!("temp dir");
        };
        er_store::root::with_process_test_storage_root(tmp.path(), || {
            let diff = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-a\n+b\n";
            let github = Arc::new(
                er_github::FakeGitHub::default()
                    .with_pr_state(Ok("OPEN".to_string()))
                    .with_pr_diff_remote(Ok(diff.to_string())),
            );
            let github_port: Arc<dyn er_github::GitHub> = github.clone();
            let mut state = review_flow_test_state(&dir);
            let ports = er_github::Ports::with_github(github_port);
            let settings = dir.path().join("config.toml");
            state.service = crate::service::test_host(ports, settings, &state.app_owner);
            let result = service_open_pr_url(
                &state,
                "https://github.com/acme/widgets/pull/7".to_string(),
                None,
            );
            assert!(result.is_ok(), "the service open path failed: {result:?}");
            // The open resolves the target, then loads the new tab's diff and
            // fills its PR section, which no prefetch warmed.
            assert_eq!(
                github.calls(),
                vec![
                    "pr_state(owner=\"acme\", repo=\"widgets\", number=7)",
                    "pr_head_oid_remote(owner=\"acme\", repo=\"widgets\", pr=7)",
                    "pr_diff_remote(owner=\"acme\", repo=\"widgets\", number=7)",
                    "pr_head_oid_remote(owner=\"acme\", repo=\"widgets\", pr=7)",
                    "overview_remote(owner=\"acme\", repo=\"widgets\", number=7)",
                    "commits_remote(owner=\"acme\", repo=\"widgets\", number=7, limit=250)",
                ]
            );
        });
    }

    #[test]
    fn switching_back_to_a_recent_pr_asks_github_nothing() {
        let dir = ReviewFlowTestDir::new();
        let Ok(tmp) = tempfile::tempdir() else {
            panic!("temp dir");
        };
        er_store::root::with_process_test_storage_root(tmp.path(), || {
            let diff = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-a\n+b\n";
            let github = Arc::new(
                er_github::FakeGitHub::default()
                    .with_pr_state(Ok("OPEN".to_string()))
                    .with_pr_head_oid_remote(Ok("h1".to_string()))
                    .with_pr_diff_remote(Ok(diff.to_string())),
            );
            let github_port: Arc<dyn er_github::GitHub> = github.clone();
            let mut state = review_flow_test_state(&dir);
            let ports = er_github::Ports::with_github(github_port);
            let settings = dir.path().join("config.toml");
            state.service = crate::service::test_host(ports, settings, &state.app_owner);
            for number in [7, 8] {
                let pr = serde_json::json!({
                    "number": number, "title": "", "head_ref": "f", "state": "OPEN",
                    "is_draft": false, "author": "you", "head_oid": "h1",
                });
                let Ok(pr) = serde_json::from_value(pr) else {
                    panic!("a listed PR");
                };
                state.app_owner.cache_pr("acme/widgets", pr);
            }
            let open = |number| {
                service_open_remote_pr(&state, "acme".into(), "widgets".into(), number, Some(true))
            };
            assert!(open(7).is_ok() && open(8).is_ok());
            let before = github.calls().len();
            assert!(open(7).is_ok());
            assert_eq!(github.calls()[before..], [] as [String; 0]);
            let tabs = state.service.registry().tabs_view();
            assert_eq!(tabs.tabs.len(), 1);
            let entry = tabs.active_entry().expect("an active tab");
            let content = state.service.tab_content(entry.key, &entry.descriptor);
            assert_eq!(content.map(|c| c.diff.files.len()), Some(1));
        });
    }
}
