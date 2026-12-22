use anyhow::{anyhow, bail, Result};
use er_core::commit::CommitInfo;
use er_git::Git;
use er_github::ports::Ports;

use super::agent_text::shown;

const PR_COMMIT_LIMIT: usize = 1_000;

#[derive(Debug, Clone, Copy)]
pub enum ItemBranch<'a> {
    CheckedOut(PrRef<'a>),
    Pr(PrRef<'a>),
}

#[derive(Debug, Clone, Copy)]
pub struct PrRef<'a> {
    pub owner: &'a str,
    pub repo: &'a str,
    pub number: u64,
}

impl std::fmt::Display for PrRef<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}#{}", self.owner, self.repo, self.number)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchCommit(String);

impl BranchCommit {
    pub fn sha(&self) -> &str {
        &self.0
    }
}

pub fn commit_on_branch(ports: &Ports, branch: ItemBranch<'_>, raw: &str) -> Result<BranchCommit> {
    let sha = commit_sha(raw)?;
    match branch {
        ItemBranch::CheckedOut(pr) => {
            let root = ports.git.repo_root_cwd()?;
            checked_out_commit(ports, &root, pr, &sha)
        }
        ItemBranch::Pr(pr) => pr_commit(ports, pr, &sha),
    }
    .map(BranchCommit)
}

fn commit_sha(raw: &str) -> Result<String> {
    let sha = raw.trim();
    if !(7..=64).contains(&sha.len()) || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!(
            "commit must be a commit sha of 7 to 64 hex digits (got {})",
            shown(sha)
        );
    }
    Ok(sha.to_ascii_lowercase())
}

fn listed(commits: &[CommitInfo], pr: PrRef<'_>, sha: &str) -> Result<Option<String>> {
    let mut matching = commits
        .iter()
        .map(|commit| commit.hash.to_ascii_lowercase())
        .filter(|hash| hash.starts_with(sha));
    match (matching.next(), matching.next()) {
        (Some(full), None) => Ok(Some(full)),
        (Some(_), Some(_)) => bail!("{sha} names more than one commit of {pr}; give more digits"),
        (None, _) => Ok(None),
    }
}

fn is_ancestor(git: &dyn Git, root: &str, ancestor: &str, of: &str) -> Result<bool> {
    let base = git
        .merge_base(root, ancestor, of)
        .map_err(|error| anyhow!("could not compare {ancestor} with {of}: {error}"))?;
    Ok(base.eq_ignore_ascii_case(ancestor))
}

fn checked_out_commit(ports: &Ports, root: &str, pr: PrRef<'_>, sha: &str) -> Result<String> {
    let (base, commits) = ports
        .github
        .pr_base_branch_and_commits(root, pr.number, PR_COMMIT_LIMIT)
        .map_err(|error| anyhow!("could not read the base and commits of {pr}: {error}"))?;
    if let Some(full) = listed(&commits, pr, sha)? {
        return Ok(full);
    }
    let git = &*ports.git;
    let full = git
        .rev_parse_commit(root, sha)
        .map_err(|_| anyhow!("{sha} is not a commit in this repository"))?
        .to_ascii_lowercase();
    if !full.starts_with(sha) {
        bail!("{sha} is not a commit in this repository");
    }
    if !is_ancestor(git, root, &full, "HEAD")? {
        bail!("{sha} is not on the checked-out branch");
    }
    let base_ref = format!("refs/remotes/origin/{base}");
    if base.is_empty() || base.starts_with('-') || git.rev_parse_verify(root, &base_ref)?.is_none()
    {
        bail!("the base of {pr} ({base_ref}) is not in this checkout; fetch origin and try again");
    }
    if is_ancestor(git, root, &full, &base_ref)? {
        bail!("{sha} is already on origin/{base}, so it is not a commit of {pr}");
    }
    Ok(full)
}

fn pr_commit(ports: &Ports, pr: PrRef<'_>, sha: &str) -> Result<String> {
    let commits = ports
        .github
        .commits_remote(pr.owner, pr.repo, pr.number, PR_COMMIT_LIMIT)
        .map_err(|error| anyhow!("could not list the commits of {pr}: {error}"))?;
    listed(&commits, pr, sha)?.ok_or_else(|| anyhow!("{sha} is not a commit of {pr}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_git::CliGit;
    use er_github::FakeGitHub;
    use std::path::Path;
    use std::sync::Arc;

    fn commit(hash: &str) -> CommitInfo {
        CommitInfo {
            hash: hash.to_string(),
            short_hash: hash.chars().take(7).collect(),
            subject: String::new(),
            author: String::new(),
            date: String::new(),
            relative_date: String::new(),
            file_count: 0,
            adds: 0,
            dels: 0,
            is_merge: false,
            diffstat_known: false,
            er_items: Vec::new(),
        }
    }

    fn pr_ports(hashes: &[&str]) -> Ports {
        Ports::with_github(Arc::new(
            FakeGitHub::default()
                .with_commits_remote(Ok(hashes.iter().map(|hash| commit(hash)).collect())),
        ))
    }

    const ACME: PrRef<'static> = PrRef {
        owner: "acme",
        repo: "widgets",
        number: 7,
    };
    const PR: ItemBranch<'static> = ItemBranch::Pr(ACME);

    #[test]
    fn a_commit_that_is_not_a_sha_is_refused_before_any_lookup() {
        let ports = Ports::for_test();
        for raw in ["HEAD", "--all", "main", "abc12", "g123456", &"a".repeat(65)] {
            assert!(commit_on_branch(&ports, PR, raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn a_pr_commit_is_found_by_its_prefix_and_stored_in_full() {
        let full = "0123456789abcdef0123456789abcdef01234567";
        let ports = pr_ports(&[full, "fedcba9876543210fedcba9876543210fedcba98"]);
        assert_eq!(
            commit_on_branch(&ports, PR, "0123456789ABC").unwrap().sha(),
            full
        );
    }

    #[test]
    fn a_sha_outside_the_pr_or_naming_two_of_its_commits_is_refused() {
        let ports = pr_ports(&[
            "abcdef0011111111111111111111111111111111",
            "abcdef0022222222222222222222222222222222",
        ]);
        let missing = commit_on_branch(&ports, PR, "1234567").unwrap_err();
        assert!(missing
            .to_string()
            .contains("is not a commit of acme/widgets#7"));
        let ambiguous = commit_on_branch(&ports, PR, "abcdef0").unwrap_err();
        assert!(ambiguous.to_string().contains("more than one"));
    }

    #[test]
    fn a_pr_whose_commits_cannot_be_listed_refuses_the_commit() {
        let ports = Ports::with_github(Arc::new(FakeGitHub::default()));
        assert!(commit_on_branch(&ports, PR, "1234567").is_err());
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("run git");
        assert!(output.status.success(), "git {args:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn local_ports(base: &str, pushed: &[&str]) -> Ports {
        Ports {
            git: Arc::new(CliGit),
            github: Arc::new(FakeGitHub::default().with_pr_base_branch_and_commits(Ok((
                base.to_string(),
                pushed.iter().map(|hash| commit(hash)).collect(),
            )))),
        }
    }

    fn head(root: &Path) -> String {
        git(root, &["rev-parse", "HEAD"])
    }

    fn found(ports: &Ports, root: &Path, sha: &str) -> Result<String> {
        checked_out_commit(ports, &root.to_string_lossy(), ACME, sha)
    }

    fn integration_repo() -> (tempfile::TempDir, String, String, String) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q", "-b", "main"]);
        git(
            root,
            &[
                "remote",
                "add",
                "origin",
                "https://example.invalid/widgets.git",
            ],
        );
        git(root, &["commit", "-q", "--allow-empty", "-m", "base"]);
        let on_main = head(root);
        git(root, &["checkout", "-q", "-b", "staging"]);
        git(
            root,
            &["commit", "-q", "--allow-empty", "-m", "staging only"],
        );
        let on_staging = head(root);
        git(
            root,
            &["update-ref", "refs/remotes/origin/staging", &on_staging],
        );
        git(root, &["update-ref", "refs/remotes/origin/main", &on_main]);
        git(root, &["checkout", "-q", "-b", "feature"]);
        git(
            root,
            &["update-ref", "refs/remotes/origin/feature", &on_staging],
        );
        git(root, &["branch", "-q", "--set-upstream-to=origin/feature"]);
        git(root, &["commit", "-q", "--allow-empty", "-m", "fix"]);
        let fix = head(root);
        (dir, on_main, on_staging, fix)
    }

    #[test]
    fn a_branch_cut_from_an_integration_branch_names_only_its_own_commits() {
        let (dir, on_main, on_staging, fix) = integration_repo();
        let ports = local_ports("staging", &[]);
        assert_eq!(
            found(&ports, dir.path(), fix.get(..10).unwrap()).unwrap(),
            fix
        );
        let staging = found(&ports, dir.path(), &on_staging).unwrap_err();
        assert!(
            staging.to_string().contains("already on origin/staging"),
            "{staging}"
        );
        assert!(found(&ports, dir.path(), &on_main).is_err());
    }

    #[test]
    fn a_branch_tracking_a_remote_of_another_name_accepts_its_pushed_commits() {
        let (dir, _, on_staging, fix) = integration_repo();
        let root = dir.path();
        git(root, &["branch", "-q", "-m", "local-fix"]);
        git(
            root,
            &["update-ref", "refs/remotes/origin/remote-fix", &fix],
        );
        git(
            root,
            &["branch", "-q", "--set-upstream-to=origin/remote-fix"],
        );
        git(root, &["commit", "-q", "--allow-empty", "-m", "unpushed"]);
        let unpushed = head(root);
        let ports = local_ports("staging", &[fix.as_str()]);
        assert_eq!(found(&ports, root, &fix).unwrap(), fix);
        assert_eq!(found(&ports, root, &unpushed).unwrap(), unpushed);
        assert!(found(&ports, root, &on_staging).is_err());
    }

    #[test]
    fn a_base_that_cannot_be_resolved_refuses_the_commit() {
        let (dir, _, _, fix) = integration_repo();
        let missing = found(&local_ports("release", &[]), dir.path(), &fix).unwrap_err();
        assert!(
            missing.to_string().contains("refs/remotes/origin/release"),
            "{missing}"
        );
        let unread = Ports {
            git: Arc::new(CliGit),
            github: Arc::new(FakeGitHub::default()),
        };
        assert!(found(&unread, dir.path(), &fix).is_err());
    }

    #[test]
    fn a_branch_whose_name_is_hex_does_not_resolve_as_a_commit() {
        let (dir, _, _, fix) = integration_repo();
        let root = dir.path();
        git(root, &["branch", "-q", "abcdef1", &fix]);
        let ports = local_ports("staging", &[]);
        let refused = found(&ports, root, "abcdef1").unwrap_err();
        assert!(refused.to_string().contains("not a commit"), "{refused}");
        assert!(found(&ports, root, "0000000").is_err());
    }

    #[test]
    fn an_off_branch_commit_is_refused() {
        let (dir, _, _, _) = integration_repo();
        let root = dir.path();
        git(root, &["checkout", "-q", "-b", "elsewhere", "staging"]);
        git(root, &["commit", "-q", "--allow-empty", "-m", "elsewhere"]);
        let elsewhere = head(root);
        git(root, &["checkout", "-q", "feature"]);
        let off = found(&local_ports("staging", &[]), root, &elsewhere).unwrap_err();
        assert!(
            off.to_string().contains("not on the checked-out branch"),
            "{off}"
        );
    }
}
