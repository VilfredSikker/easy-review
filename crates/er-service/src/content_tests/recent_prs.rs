use std::collections::HashMap;
use std::sync::Mutex;

use super::*;
use crate::app_records::pr_cache::PrCacheMap;
use crate::app_records::sidebar::PrInfo;
use crate::app_registry::AppRegistry;
use crate::recent_prs::{RecentPrKey, RecentPrs, RECENT_PR_LIMIT, RECENT_PR_TTL};

fn send(handle: &WorkspaceHandle, command: Command) -> anyhow::Result<Reply> {
    Ok(handle.send_and_wait_with(command, WAIT)?)
}

fn github() -> Arc<FakeGitHub> {
    Arc::new(
        FakeGitHub::default()
            .with_pr_diff_remote(Ok(RAW.to_string()))
            .with_pr_head_oid_remote(Ok("h1".to_string()))
            .with_overview_remote(Ok(Some(overview())))
            .with_commits_remote(Ok(Vec::new())),
    )
}

fn overview() -> er_github::PrOverviewData {
    er_github::PrOverviewData {
        number: 7,
        title: String::new(),
        body: String::new(),
        state: "OPEN".to_string(),
        author: "you".to_string(),
        url: String::new(),
        base_branch: "main".to_string(),
        head_branch: "feature".to_string(),
        checks: Vec::new(),
        reviewers: Vec::new(),
        checks_error: None,
    }
}

fn pr_tab(root: Option<&str>, repo: &str, number: u64) -> TabDescriptor {
    let local = |root: &str| TabDescriptor {
        kind: TabKind::LocalPr,
        repo_root: root.to_string(),
        pr_owner: Some("acme".to_string()),
        pr_repo: Some(repo.to_string()),
        pr_number: Some(number),
        ..working_tab(root)
    };
    if let Some(root) = root {
        return local(root);
    }
    TabDescriptor {
        kind: TabKind::RemotePr,
        repo_root: String::new(),
        pr_owner: Some("acme".to_string()),
        pr_repo: Some(repo.to_string()),
        pr_number: Some(number),
        ..working_tab("")
    }
}

fn listed(number: u64, head: &str) -> anyhow::Result<PrInfo> {
    Ok(serde_json::from_value(serde_json::json!({
        "number": number,
        "title": "",
        "head_ref": "feature",
        "state": "OPEN",
        "is_draft": false,
        "author": "you",
        "head_oid": head,
    }))?)
}

struct Switcher {
    handle: WorkspaceHandle,
    github: Arc<FakeGitHub>,
    list: PrCacheMap,
    registry: Arc<AppRegistry>,
    open: Option<TabKey>,
    root: Option<String>,
    repo: String,
}

impl Switcher {
    fn new(github: Arc<FakeGitHub>) -> Self {
        let ports = Ports {
            git: git(RAW),
            github: github.clone(),
        };
        let registry = Arc::new(AppRegistry::in_memory(ports.clone()));
        let list: PrCacheMap = Arc::new(Mutex::new(HashMap::new()));
        registry.read_pr_list(Arc::clone(&list));
        let deps = WorkspaceDeps::new(ports).with_app_registry(Arc::clone(&registry));
        Self {
            handle: spawn(deps),
            github,
            list,
            registry,
            open: None,
            root: None,
            repo: "widgets".to_string(),
        }
    }

    fn list(&self, prs: &[(u64, &str)]) -> anyhow::Result<()> {
        let rows = prs
            .iter()
            .map(|(number, head)| listed(*number, head))
            .collect::<anyhow::Result<Vec<_>>>()?;
        self.list
            .lock()
            .map_err(|_| anyhow::anyhow!("poisoned"))?
            .insert(format!("acme/{}", self.repo), rows);
        Ok(())
    }

    fn open(&mut self, number: u64) -> anyhow::Result<Arc<crate::TabContent>> {
        let tab = pr_tab(self.root.as_deref(), &self.repo, number);
        let view = match self.open {
            Some(key) => self.registry.send(crate::AppCommand::ReplaceTab {
                key,
                tab: tab.clone(),
            })?,
            None => self
                .registry
                .send(crate::AppCommand::NewTab { tab: tab.clone() })?,
        };
        let crate::protocol::Reply::Tabs(view) = view else {
            anyhow::bail!("the registry answered {view:?}");
        };
        if let Some(old) = self.open {
            send(&self.handle, Command::DropTab { key: old })?;
        }
        let key = view
            .active
            .ok_or_else(|| anyhow::anyhow!("no active tab"))?;
        send(
            &self.handle,
            Command::LoadTab {
                key,
                tab,
                mode: None,
            },
        )?;
        self.open = Some(key);
        content_of(&self.handle.view(), key)
    }

    fn calls(&self) -> usize {
        self.github.calls().len()
    }
}

#[test]
fn coming_back_to_a_recent_pr_makes_no_github_call() -> anyhow::Result<()> {
    with_root(|_| {
        let mut at = Switcher::new(github());
        at.list(&[(7, "h1"), (8, "h1")])?;
        let first = at.open(7)?;
        at.open(8)?;
        let before = at.calls();
        let back = at.open(7)?;
        assert_eq!(at.calls(), before, "{:?}", at.github.calls());
        assert!(
            Arc::ptr_eq(&first.diff, &back.diff),
            "the diff was read again"
        );
        assert_eq!(back.pr.head_oid.as_deref(), Some("h1"));
        assert_eq!(back.diff.files.len(), 2);
        Ok(())
    })
}

#[test]
fn a_moved_head_loads_the_pr_again() -> anyhow::Result<()> {
    with_root(|_| {
        let mut at = Switcher::new(github());
        at.list(&[(7, "h1"), (8, "h1")])?;
        let first = at.open(7)?;
        at.open(8)?;
        at.list(&[(7, "h2"), (8, "h1")])?;
        let diffs = |at: &Switcher| {
            let calls = at.github.calls();
            calls
                .iter()
                .filter(|c| c.starts_with("pr_diff_remote("))
                .count()
        };
        let before = diffs(&at);
        let back = at.open(7)?;
        assert_eq!(diffs(&at), before + 1, "the moved PR was not fetched again");
        assert!(!Arc::ptr_eq(&first.diff, &back.diff));
        Ok(())
    })
}

#[test]
fn with_no_listed_head_a_recent_pr_is_trusted_for_its_ttl() -> anyhow::Result<()> {
    with_root(|_| {
        let mut at = Switcher::new(github());
        let first = at.open(7)?;
        at.open(8)?;
        let before = at.calls();
        let back = at.open(7)?;
        assert_eq!(at.calls(), before, "{:?}", at.github.calls());
        assert!(Arc::ptr_eq(&first.diff, &back.diff));
        Ok(())
    })
}

#[test]
fn the_oldest_recent_pr_is_evicted_past_the_limit() -> anyhow::Result<()> {
    with_root(|_| {
        let mut at = Switcher::new(github());
        let numbers: Vec<u64> = (1..=RECENT_PR_LIMIT as u64 + 2).collect();
        let heads: Vec<(u64, &str)> = numbers.iter().map(|n| (*n, "h1")).collect();
        at.list(&heads)?;
        let mut keys = Vec::new();
        for number in &numbers {
            keys.push(RecentPrKey::of(&at.open(*number)?.tab));
        }
        let recent = at.registry.recent_prs();
        assert_eq!(recent.len(), RECENT_PR_LIMIT);
        let first = keys[0].clone().ok_or_else(|| anyhow::anyhow!("no key"))?;
        assert!(recent.take(&first).is_none(), "the oldest PR was kept");
        let kept = keys[1].clone().ok_or_else(|| anyhow::anyhow!("no key"))?;
        assert!(recent.take(&kept).is_some(), "a recent PR was evicted");
        Ok(())
    })
}

#[test]
fn a_click_after_a_hover_prefetch_takes_the_warmed_diff() -> anyhow::Result<()> {
    with_root(|_| {
        let at = Switcher::new(github());
        at.list(&[(7, "h1")])?;
        at.registry
            .send(crate::AppCommand::PrefetchRemoteOpenTarget {
                owner: "acme".to_string(),
                repo: "widgets".to_string(),
                number: 7,
            })?;
        let deadline = Instant::now() + WAIT;
        while at
            .registry
            .remote_pr_open_entry("acme", "widgets", 7)
            .is_none()
        {
            anyhow::ensure!(Instant::now() < deadline, "the prefetch never landed");
            std::thread::yield_now();
        }
        let diffs = |at: &Switcher| {
            let calls = at.github.calls();
            calls
                .iter()
                .filter(|c| c.starts_with("pr_diff_remote("))
                .count()
        };
        let before = diffs(&at);
        let mut at = at;
        let opened = at.open(7)?;
        assert_eq!(diffs(&at), before, "the click fetched the diff again");
        assert_eq!(opened.diff.files.len(), 2);
        assert_eq!(opened.pr.head_oid.as_deref(), Some("h1"));
        Ok(())
    })
}

#[test]
fn a_local_pr_comes_back_without_github() -> anyhow::Result<()> {
    with_root(|repo| {
        let github = Arc::new(FakeGitHub::default().with_pr_diff(Ok(RAW.to_string())));
        let mut at = Switcher::new(github);
        at.root = Some(repo.to_string());
        at.list(&[(7, "h1"), (8, "h1")])?;
        let first = at.open(7)?;
        at.open(8)?;
        let before = at.calls();
        let back = at.open(7)?;
        assert_eq!(at.calls(), before, "{:?}", at.github.calls());
        assert!(Arc::ptr_eq(&first.diff, &back.diff));
        at.list(&[(7, "h2"), (8, "h1")])?;
        at.open(8)?;
        let before = at.calls();
        at.open(7)?;
        assert!(
            at.calls() > before,
            "a moved local PR was not fetched again"
        );
        Ok(())
    })
}

fn moved_github() -> Arc<FakeGitHub> {
    Arc::new(
        FakeGitHub::default()
            .with_pr_diff_remote(Ok(RAW.to_string()))
            .with_pr_head_oid_remote(Ok("h2".to_string()))
            .with_overview_remote(Ok(Some(overview())))
            .with_commits_remote(Ok(Vec::new())),
    )
}

fn diffs(at: &Switcher) -> usize {
    let calls = at.github.calls();
    calls
        .iter()
        .filter(|c| c.starts_with("pr_diff_remote("))
        .count()
}

#[test]
fn past_the_ttl_a_stale_list_is_checked_against_the_live_head() -> anyhow::Result<()> {
    with_root(|_| {
        let mut at = Switcher::new(moved_github());
        at.list(&[(7, "h1"), (8, "h1")])?;
        at.open(7)?;
        at.open(8)?;
        at.registry.recent_prs().age(RECENT_PR_TTL * 2);
        let before = diffs(&at);
        at.open(7)?;
        assert_eq!(
            diffs(&at),
            before + 1,
            "a PR that moved under a stale list was shown"
        );
        Ok(())
    })
}

#[test]
fn past_the_ttl_one_head_check_confirms_a_listed_pr() -> anyhow::Result<()> {
    with_root(|_| {
        let mut at = Switcher::new(github());
        at.list(&[(7, "h1"), (8, "h1")])?;
        let first = at.open(7)?;
        at.open(8)?;
        at.registry.recent_prs().age(RECENT_PR_TTL * 2);
        let before = at.calls();
        let back = at.open(7)?;
        let calls = at.github.calls();
        assert_eq!(calls[before..].len(), 1, "{calls:?}");
        assert!(calls[before].starts_with("pr_head_oid_remote("));
        assert!(Arc::ptr_eq(&first.diff, &back.diff));
        Ok(())
    })
}

#[test]
fn a_refresh_files_the_tab_under_the_head_it_was_refreshed_at() -> anyhow::Result<()> {
    with_root(|_| {
        let mut at = Switcher::new(github());
        at.list(&[(7, "h1"), (8, "h1")])?;
        let key = at.open(7).map(|content| content.key)?;
        at.list(&[(7, "h2"), (8, "h1")])?;
        send(&at.handle, refresh(key))?;
        let refreshed = content_of(&at.handle.view(), key)?;
        at.open(8)?;
        let before = at.calls();
        let back = at.open(7)?;
        assert_eq!(at.calls(), before, "{:?}", at.github.calls());
        assert!(Arc::ptr_eq(&refreshed.diff, &back.diff));
        Ok(())
    })
}

#[test]
fn the_same_number_in_two_repos_stays_apart() -> anyhow::Result<()> {
    with_root(|_| {
        let mut at = Switcher::new(github());
        at.list(&[(7, "h1")])?;
        let widgets = at.open(7)?;
        at.repo = "gadgets".to_string();
        at.list(&[(7, "h1")])?;
        let before = diffs(&at);
        let gadgets = at.open(7)?;
        assert_eq!(diffs(&at), before + 1, "another repo's PR 7 was taken");
        assert!(!Arc::ptr_eq(&widgets.diff, &gadgets.diff));
        at.repo = "widgets".to_string();
        let before = at.calls();
        let back = at.open(7)?;
        assert_eq!(at.calls(), before, "{:?}", at.github.calls());
        assert!(Arc::ptr_eq(&widgets.diff, &back.diff));
        Ok(())
    })
}

#[test]
fn the_byte_budget_evicts_the_oldest() -> anyhow::Result<()> {
    with_root(|_| {
        let mut at = Switcher::new(github());
        at.list(&[(7, "h1"), (8, "h1"), (9, "h1")])?;
        let contents = [at.open(7)?, at.open(8)?, at.open(9)?];
        let bytes = crate::recent_prs::held_bytes(&contents[0]);
        assert!(
            bytes > contents[0].diff.meta.raw.len() * 2,
            "the parsed lines are not counted"
        );
        let recent = RecentPrs::with_budget(bytes * 2 + 1);
        for content in &contents {
            recent.remember(TabKey::next(), Some(Arc::clone(content)));
        }
        assert_eq!(recent.len(), 2);
        let key =
            |i: usize| RecentPrKey::of(&contents[i].tab).ok_or_else(|| anyhow::anyhow!("no key"));
        assert!(recent.take(&key(0)?).is_none(), "the oldest PR was kept");
        assert!(recent.take(&key(1)?).is_some());
        assert!(recent.take(&key(2)?).is_some());
        Ok(())
    })
}

#[test]
fn a_refresh_that_failed_after_the_list_moved_leaves_the_tab_under_its_old_head(
) -> anyhow::Result<()> {
    with_root(|_| {
        let mut at = Switcher::new(github());
        at.list(&[(7, "h1"), (8, "h1")])?;
        let key = at.open(7).map(|content| content.key)?;
        at.list(&[(7, "h2"), (8, "h1")])?;
        at.github.set_pr_diff_remote(Err(er_github::GhError::Local {
            message: "offline".to_string(),
        }));
        assert!(
            send(&at.handle, refresh(key)).is_err(),
            "the refresh did not fail"
        );
        at.github.set_pr_diff_remote(Ok(RAW.to_string()));
        at.open(8)?;
        let before = diffs(&at);
        at.open(7)?;
        assert_eq!(
            diffs(&at),
            before + 1,
            "the old diff was filed under the new head"
        );
        Ok(())
    })
}

#[test]
fn a_tab_dropped_mid_refresh_stays_under_its_old_head() -> anyhow::Result<()> {
    with_root(|_| {
        let mut at = Switcher::new(github());
        at.list(&[(7, "h1"), (8, "h1")])?;
        let content = at.open(7)?;
        at.list(&[(7, "h2"), (8, "h1")])?;
        at.registry
            .recent_prs()
            .refile(content.key, Some("h2".to_string()), &content);
        at.open(8)?;
        let before = diffs(&at);
        at.open(7)?;
        assert_eq!(
            diffs(&at),
            before + 1,
            "the old diff was filed under the new head"
        );
        Ok(())
    })
}

#[test]
fn a_second_refresh_does_not_file_the_first_ones_diff_under_the_newer_head() -> anyhow::Result<()> {
    with_root(|_| {
        let mut at = Switcher::new(github());
        at.list(&[(7, "h1")])?;
        let before = at.open(7)?;
        at.list(&[(7, "h3"), (8, "h1")])?;
        let recent = RecentPrs::with_budget(usize::MAX);
        recent.opened(before.key, Some("h1".to_string()));
        recent.refile(before.key, Some("h2".to_string()), &before);
        recent.refile(before.key, Some("h3".to_string()), &before);
        assert!(send(&at.handle, refresh(before.key)).is_ok());
        let landed = at.open(7)?;
        assert!(!Arc::ptr_eq(&before.diff.meta, &landed.diff.meta));
        recent.remember(before.key, Some(Arc::clone(&landed)));
        let key = RecentPrKey::of(&landed.tab).ok_or_else(|| anyhow::anyhow!("no key"))?;
        let kept = recent
            .take(&key)
            .ok_or_else(|| anyhow::anyhow!("not kept"))?;
        assert_eq!(kept.built.as_deref(), Some("h2"));
        Ok(())
    })
}
