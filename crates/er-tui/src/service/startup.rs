//! The TUI's start: the command line's targets become registry tabs, each
//! loaded on its workspace's actor.

use anyhow::Context;
use er_service::front_end::github;
use er_service::front_end::tabs_record::{TabDescriptor, TabKind};
use er_service::front_end::TabKey;
use er_service::{AppCommand, Command, Reply, ReplyReceiver, ServiceHost};

#[derive(Debug, Default)]
pub struct Args {
    pub paths: Vec<String>,
    pub pr: Option<u64>,
    pub filter: Option<String>,
    pub remote: bool,
    pub target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartTab {
    pub tab: TabDescriptor,
    pub fetch_pr_refs: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Start {
    pub tabs: Vec<StartTab>,
    pub notices: Vec<String>,
    /// `--filter`, which the first tab applies before its session restores.
    pub filter: Option<String>,
}

pub fn plan(args: &Args, ports: &er_service::front_end::Ports) -> anyhow::Result<Start> {
    let git = &*ports.git;
    let mut start = Start {
        filter: args.filter.clone(),
        ..Start::default()
    };
    if args.remote {
        ports.github.ensure_installed()?;
        for url in args
            .paths
            .iter()
            .filter(|path| github::is_github_pr_url(path))
        {
            let pr = github::parse_github_pr_url(url)
                .ok_or_else(|| anyhow::anyhow!("Invalid GitHub PR URL: {url}"))?;
            start.tabs.push(remote_pr(pr));
        }
        return Ok(start);
    }
    if args.paths.is_empty() {
        start.tabs.push(working(git.repo_root_cwd()?));
    }
    for path in &args.paths {
        if github::is_github_pr_url(path) {
            let pr = github::parse_github_pr_url(path)
                .ok_or_else(|| anyhow::anyhow!("Invalid GitHub PR URL: {path}"))?;
            let root = git
                .repo_root_cwd()
                .context("Cannot open PR URL: not in a git repository. Clone the repo first.")?;
            start
                .tabs
                .push(local_pr(root, pr.number, Some((pr.owner, pr.repo))));
        } else {
            let dir = er_service::front_end::git::canonical_dir(path)
                .with_context(|| format!("Path not found: {path}"))?;
            let root = git
                .repo_root_in(&dir.to_string_lossy())
                .with_context(|| format!("Not a git repository: {path}"))?;
            start.tabs.push(working(root));
        }
    }
    if let (Some(number), Some(first)) = (args.pr, start.tabs.first_mut()) {
        ports.github.ensure_installed()?;
        let root = first.tab.repo_root.clone();
        // The repo names the PR, so an open of the same PR from the Open hub
        // finds this tab (`same_pr`) instead of listing a second one.
        let repo = ports.github.get_repo_info(git, &root).ok();
        *first = local_pr(root, number, repo);
    }
    for start_tab in &mut start.tabs {
        start_tab.tab.base_ref.clone_from(&args.target);
    }
    Ok(start)
}

pub fn resume_hint(tabs: &[TabDescriptor]) -> Option<String> {
    let remote = |tab: &TabDescriptor| tab.kind == TabKind::RemotePr;
    if tabs.len() <= 1 && !tabs.iter().any(remote) {
        return None;
    }
    let mut urls = Vec::new();
    let mut targets: Vec<(Option<&str>, Vec<String>)> = Vec::new();
    let mut prs = Vec::new();
    for tab in tabs {
        let root = shell_arg(&tab.repo_root);
        match (&tab.pr_owner, &tab.pr_repo, tab.pr_number) {
            (Some(owner), Some(repo), Some(number)) if remote(tab) => {
                let url = format!("https://github.com/{owner}/{repo}/pull/{number}");
                urls.push(shell_arg(&url));
            }
            (_, _, Some(number)) if tab.kind == TabKind::LocalPr => {
                prs.push(format!("er --pr {number} {root}"));
            }
            _ => {
                let target = tab.base_ref.as_deref();
                match targets.iter_mut().find(|(at, _)| *at == target) {
                    Some((_, roots)) => roots.push(root),
                    None => targets.push((target, vec![root])),
                }
            }
        }
    }
    let mut lines: Vec<String> = targets
        .into_iter()
        .map(|(target, roots)| {
            let flag = target.map(|base| format!(" --target {}", shell_arg(base)));
            format!("er{} {}", flag.unwrap_or_default(), roots.join(" "))
        })
        .collect();
    lines.extend(prs);
    if !urls.is_empty() {
        lines.push(format!("er --remote {}", urls.join(" ")));
    }
    Some(lines.join("\n"))
}

fn shell_arg(arg: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "/._-:@+=,".contains(c);
    if !arg.is_empty() && arg.chars().all(plain) {
        return arg.to_string();
    }
    format!("'{}'", arg.replace('\'', r"'\''"))
}

fn descriptor(kind: TabKind, repo_root: String) -> TabDescriptor {
    TabDescriptor {
        kind,
        repo_root,
        branch: None,
        pr_owner: None,
        pr_repo: None,
        pr_number: None,
        pr_head_ref: None,
        base_ref: None,
        extra: serde_json::Map::new(),
    }
}

pub fn working(repo_root: String) -> StartTab {
    StartTab {
        tab: descriptor(TabKind::Working, repo_root),
        fetch_pr_refs: false,
    }
}

pub fn remote_pr(pr: github::PrRef) -> StartTab {
    let mut tab = descriptor(TabKind::RemotePr, String::new());
    tab.pr_owner = Some(pr.owner);
    tab.pr_repo = Some(pr.repo);
    tab.pr_number = Some(pr.number);
    StartTab {
        tab,
        fetch_pr_refs: false,
    }
}

fn local_pr(repo_root: String, number: u64, repo: Option<(String, String)>) -> StartTab {
    let mut tab = descriptor(TabKind::LocalPr, repo_root);
    tab.pr_number = Some(number);
    if let Some((owner, name)) = repo {
        tab.pr_owner = Some(owner);
        tab.pr_repo = Some(name);
    }
    StartTab {
        tab,
        fetch_pr_refs: true,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    Nothing,
    FetchPrRefs,
    Commit,
    Push,
    Reviewed {
        advance_from: Option<usize>,
    },
    Watched,
    WatchedDelete,
    SnapshotSaved,
    Composed,
    Posted,
    Synced,
    Approved,
    Deleted,
    Closed,
    Dismissed {
        kept: bool,
    },
    Remembered,
    Memory,
    FixApplied,
    Checklist {
        checked: bool,
    },
    ReviewRead,
    ReviewEdit,
    ReviewSubmit,
    ModeSwitched {
        pr_diff: bool,
    },
    Refreshed(Refresh),
    BaseChanged,
    Context {
        auto: bool,
    },
    CommitSelected,
    MoreHistory,
    Cleared(super::clears::Clear),
    StackRead,
    Worktrees,
    PrRefreshed {
        github_count: usize,
        local_count: usize,
    },
    Rerun(super::ai_runs::Rerun),
}

impl After {
    pub const fn follows(self) -> bool {
        matches!(
            self,
            Self::ModeSwitched { .. } | Self::Refreshed(_) | Self::BaseChanged
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    Key,
    Sort,
    Watched { files: usize },
}

impl Refresh {
    pub fn diff(self, key: TabKey) -> Command {
        Command::RefreshDiff {
            key,
            force: false,
            adopt_head_oid: None,
            background: matches!(self, Self::Watched { .. }),
        }
    }
}

pub struct Pending {
    pub key: TabKey,
    pub workspace: String,
    pub replies: ReplyReceiver,
    pub after: After,
    pub retry: Option<(Command, u8)>,
}

pub fn open(host: &ServiceHost, start: &Start) -> anyhow::Result<(Vec<TabKey>, Vec<Pending>)> {
    let mut keys = Vec::new();
    for start_tab in &start.tabs {
        let reply = host.registry().send(AppCommand::NewTab {
            tab: start_tab.tab.clone(),
        })?;
        let Reply::Tabs(view) = reply else {
            anyhow::bail!("a new tab answered {reply:?}");
        };
        keys.extend(view.active);
    }
    let mut pending = Vec::new();
    if let (Some(&first), Some(start_tab)) = (keys.first(), start.tabs.first()) {
        host.registry().send(AppCommand::SelectTab { key: first })?;
        pending.push(load(host, first, start_tab));
    }
    Ok((keys, pending))
}

pub fn load(host: &ServiceHost, key: TabKey, start_tab: &StartTab) -> Pending {
    let workspace = start_tab.tab.workspace_key();
    let replies = host.post(
        &workspace,
        Command::LoadTab {
            key,
            tab: start_tab.tab.clone(),
            mode: None,
        },
    );
    let after = if start_tab.fetch_pr_refs {
        After::FetchPrRefs
    } else {
        After::Nothing
    };
    Pending {
        key,
        workspace,
        replies,
        after,
        retry: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resume_hint_quotes_paths_and_gives_each_kind_its_own_line() {
        let mut targeted = working("/src/northwind ledger".into()).tab;
        targeted.base_ref = Some("release/v2".into());
        let plain = working("/src/o'brien".into()).tab;
        let local = local_pr("/src/ledger".into(), 7, None).tab;
        let remote = remote_pr(github::PrRef {
            owner: "northwind".into(),
            repo: "ledger".into(),
            number: 5,
        })
        .tab;
        let hint = resume_hint(&[targeted, plain, local, remote]).expect("four tabs");
        assert_eq!(
            hint,
            [
                "er --target release/v2 '/src/northwind ledger'",
                r"er '/src/o'\''brien'",
                "er --pr 7 /src/ledger",
                "er --remote https://github.com/northwind/ledger/pull/5",
            ]
            .join("\n")
        );
    }
}
