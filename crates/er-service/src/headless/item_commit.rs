use anyhow::{anyhow, bail, Result};
use er_git::Git;
use er_github::ports::Ports;

use super::agent_text::shown;

const PR_COMMIT_LIMIT: usize = 1_000;

#[derive(Debug, Clone, Copy)]
pub enum ItemBranch<'a> {
    CheckedOut,
    Pr {
        owner: &'a str,
        repo: &'a str,
        number: u64,
    },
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
        ItemBranch::CheckedOut => {
            let root = ports.git.repo_root_cwd()?;
            checked_out_commit(&*ports.git, &root, &sha)
        }
        ItemBranch::Pr {
            owner,
            repo,
            number,
        } => pr_commit(ports, owner, repo, number, &sha),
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

fn checked_out_commit(git: &dyn Git, root: &str, sha: &str) -> Result<String> {
    let full = git
        .rev_parse_commit(root, sha)
        .map_err(|_| anyhow!("{sha} is not a commit in this repository"))?
        .to_ascii_lowercase();
    let on_head = git
        .merge_base(root, &full, "HEAD")
        .is_ok_and(|base| base.eq_ignore_ascii_case(&full));
    if !on_head {
        bail!("{sha} is not on the checked-out branch");
    }
    if let Ok(base) = git.detect_base_branch(root) {
        let on_base = git
            .merge_base(root, &full, &base)
            .is_ok_and(|found| found.eq_ignore_ascii_case(&full));
        if on_base {
            bail!("{sha} is already on {base}, so it is not a commit of this branch");
        }
    }
    Ok(full)
}

fn pr_commit(ports: &Ports, owner: &str, repo: &str, number: u64, sha: &str) -> Result<String> {
    let commits = ports
        .github
        .commits_remote(owner, repo, number, PR_COMMIT_LIMIT)
        .map_err(|error| {
            anyhow!("could not list the commits of {owner}/{repo}#{number}: {error}")
        })?;
    let mut matching = commits
        .iter()
        .map(|commit| commit.hash.to_ascii_lowercase())
        .filter(|hash| hash.starts_with(sha));
    match (matching.next(), matching.next()) {
        (Some(full), None) => Ok(full),
        (Some(_), Some(_)) => {
            bail!("{sha} names more than one commit of {owner}/{repo}#{number}; give more digits")
        }
        (None, _) => bail!("{sha} is not a commit of {owner}/{repo}#{number}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::commit::CommitInfo;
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
        }
    }

    fn pr_ports(hashes: &[&str]) -> Ports {
        Ports::with_github(Arc::new(
            FakeGitHub::default()
                .with_commits_remote(Ok(hashes.iter().map(|hash| commit(hash)).collect())),
        ))
    }

    const PR: ItemBranch<'static> = ItemBranch::Pr {
        owner: "acme",
        repo: "widgets",
        number: 7,
    };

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

    #[test]
    fn a_checked_out_commit_must_be_on_the_branch_and_not_on_its_base() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q", "-b", "main"]);
        git(root, &["commit", "-q", "--allow-empty", "-m", "base"]);
        let on_main = git(root, &["rev-parse", "HEAD"]);
        git(root, &["checkout", "-q", "-b", "elsewhere"]);
        git(root, &["commit", "-q", "--allow-empty", "-m", "elsewhere"]);
        let elsewhere = git(root, &["rev-parse", "HEAD"]);
        git(root, &["checkout", "-q", "main"]);
        git(root, &["checkout", "-q", "-b", "feature"]);
        git(root, &["commit", "-q", "--allow-empty", "-m", "fix"]);
        let fix = git(root, &["rev-parse", "HEAD"]);
        let root = root.to_string_lossy().into_owned();
        let found = |sha: &str| checked_out_commit(&CliGit, &root, sha);
        assert_eq!(found(fix.get(..10).unwrap()).unwrap(), fix);
        let off_branch = found(&elsewhere).unwrap_err();
        assert!(off_branch
            .to_string()
            .contains("not on the checked-out branch"));
        let on_base = found(&on_main).unwrap_err();
        assert!(on_base.to_string().contains("already on main"));
        assert!(found("0000000").is_err());
    }
}
