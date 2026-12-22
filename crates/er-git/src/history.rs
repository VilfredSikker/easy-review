use std::collections::{HashMap, HashSet};

use crate::{CommitInfo, Git};
use er_core::tab_identity::DiffMode;

pub const HISTORY_PAGE: usize = 50;

pub const SCROLLER_LIMIT: usize = 10;

#[derive(Debug, Clone, Copy)]
pub struct HistorySource<'a> {
    pub repo_root: &'a str,
    pub current_branch: &'a str,
    pub base_branch: &'a str,
    pub pr_number: Option<u64>,
    pub local_branch_view: Option<&'a str>,
    pub pr_head_ref: Option<&'a str>,
    pub checkout_root: Option<&'a str>,
    pub is_remote: bool,
    pub return_mode: DiffMode,
}

impl<'a> HistorySource<'a> {
    pub const fn is_pr_review_tab(&self) -> bool {
        self.pr_number.is_some() && self.local_branch_view.is_some()
    }

    pub fn commit_log_root(&self) -> &'a str {
        self.checkout_root.unwrap_or(self.repo_root)
    }

    pub fn commit_head_ref(&self) -> &'a str {
        self.local_branch_view.unwrap_or(self.current_branch)
    }

    pub fn log_source(&self) -> (String, String) {
        match self.pr_head_ref {
            Some(pr_head) if self.return_mode == DiffMode::PrDiff => {
                (pr_head.to_string(), self.repo_root.to_string())
            }
            _ => (
                self.commit_head_ref().to_string(),
                self.commit_log_root().to_string(),
            ),
        }
    }
}

pub const fn return_mode(from: DiffMode, tour_is_pr: bool, is_remote: bool) -> DiffMode {
    let from_pr = matches!(from, DiffMode::PrDiff)
        || (matches!(from, DiffMode::Tour) && tour_is_pr)
        || is_remote;
    if from_pr {
        DiffMode::PrDiff
    } else {
        DiffMode::Branch
    }
}

pub fn history_commits(
    git: &dyn Git,
    source: &HistorySource<'_>,
    pr_commits: &[CommitInfo],
) -> (Vec<CommitInfo>, bool) {
    let from_pr = source.return_mode == DiffMode::PrDiff;
    if source.is_pr_review_tab() || (from_pr && (source.is_remote || !pr_commits.is_empty())) {
        return (pr_commits.to_vec(), true);
    }
    (more_commits(git, source, 0), false)
}

pub fn more_commits(git: &dyn Git, source: &HistorySource<'_>, skip: usize) -> Vec<CommitInfo> {
    let (head_ref, log_root) = source.log_source();
    git.log_range(source.base_branch, &head_ref, &log_root, HISTORY_PAGE, skip)
        .unwrap_or_default()
}

pub fn scroller_commits(
    git: &dyn Git,
    source: &HistorySource<'_>,
    history: Option<&[CommitInfo]>,
    pr_commits: &[CommitInfo],
) -> Vec<CommitInfo> {
    if let Some(history) = history {
        return history.iter().take(SCROLLER_LIMIT).cloned().collect();
    }
    if source.pr_number.is_some() {
        return pr_commits.iter().take(SCROLLER_LIMIT).cloned().collect();
    }
    let log_root = source.commit_log_root();
    let ranged = git
        .log_range(
            source.base_branch,
            source.commit_head_ref(),
            log_root,
            SCROLLER_LIMIT,
            0,
        )
        .unwrap_or_default();
    if ranged.is_empty() {
        git.log_head(log_root, SCROLLER_LIMIT).unwrap_or_default()
    } else {
        ranged
    }
}

pub const fn listed_by_github(source: &HistorySource<'_>, history_loaded: bool) -> bool {
    source.pr_number.is_some() && (!history_loaded || source.local_branch_view.is_some())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitMeta {
    pub stats: HashMap<String, (usize, usize, usize)>,
    pub unpushed: HashSet<String>,
}

pub fn commit_meta(
    git: &dyn Git,
    source: &HistorySource<'_>,
    listed_by_github: bool,
    commits: &[CommitInfo],
) -> CommitMeta {
    let log_root = source.commit_log_root();
    let missing: Vec<&str> = commits
        .iter()
        .filter(|c| !c.diffstat_known)
        .map(|c| c.hash.as_str())
        .collect();
    let stats = git.commit_shortstats(log_root, &missing);
    let unpushed = if listed_by_github {
        HashSet::new()
    } else {
        let pushed_refs: Vec<&str> = source.pr_head_ref.into_iter().collect();
        git.unpushed_shas(
            log_root,
            source.commit_head_ref(),
            &pushed_refs,
            SCROLLER_LIMIT,
        )
    };
    CommitMeta { stats, unpushed }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrollerCommit {
    pub sha: String,
    pub title: String,
    pub author: String,
    pub committed_at: String,
    pub additions: Option<usize>,
    pub deletions: Option<usize>,
    pub unpushed: bool,
    pub er_items: Vec<String>,
}

pub fn scroller_rows(commits: Vec<CommitInfo>, meta: &CommitMeta) -> Vec<ScrollerCommit> {
    commits
        .into_iter()
        .map(|c| {
            let (additions, deletions) = if c.diffstat_known {
                (Some(c.adds), Some(c.dels))
            } else {
                meta.stats
                    .get(&c.hash)
                    .map_or((None, None), |s| (Some(s.1), Some(s.2)))
            };
            ScrollerCommit {
                unpushed: meta.unpushed.contains(&c.hash),
                sha: c.hash,
                title: c.subject,
                author: c.author,
                committed_at: c.date,
                additions,
                deletions,
                er_items: c.er_items,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeGit;

    fn commit(hash: &str, known: bool) -> CommitInfo {
        CommitInfo {
            hash: hash.to_string(),
            short_hash: hash.to_string(),
            subject: format!("subject {hash}"),
            author: "a".to_string(),
            date: "2026-11-01T00:00:00Z".to_string(),
            relative_date: String::new(),
            file_count: 1,
            adds: 3,
            dels: 1,
            is_merge: false,
            diffstat_known: known,
            er_items: Vec::new(),
        }
    }

    fn source(return_mode: DiffMode) -> HistorySource<'static> {
        HistorySource {
            repo_root: "/repo",
            current_branch: "feature",
            base_branch: "main",
            pr_number: None,
            local_branch_view: None,
            pr_head_ref: None,
            checkout_root: None,
            is_remote: false,
            return_mode,
        }
    }

    fn hashes(commits: &[CommitInfo]) -> Vec<&str> {
        commits.iter().map(|c| c.hash.as_str()).collect()
    }

    #[test]
    fn history_returns_to_the_pr_diff_only_from_it_a_tour_of_it_or_a_remote_pr() {
        assert_eq!(
            return_mode(DiffMode::PrDiff, false, false),
            DiffMode::PrDiff
        );
        assert_eq!(return_mode(DiffMode::Tour, true, false), DiffMode::PrDiff);
        assert_eq!(return_mode(DiffMode::Tour, false, false), DiffMode::Branch);
        assert_eq!(
            return_mode(DiffMode::Unstaged, false, true),
            DiffMode::PrDiff
        );
        assert_eq!(
            return_mode(DiffMode::Staged, false, false),
            DiffMode::Branch
        );
    }

    #[test]
    fn history_lists_the_branch_log_or_the_prs_commits() {
        let git = FakeGit::default().with_log_range(Ok(vec![commit("b1", true)]));
        let mut branch = source(DiffMode::Branch);
        branch.checkout_root = Some("/wt");
        let (commits, all_loaded) = history_commits(&git, &branch, &[commit("p1", false)]);
        assert_eq!(hashes(&commits), ["b1"]);
        assert!(!all_loaded);
        assert_eq!(
            git.calls(),
            [r#"log_range(from="main", to="feature", repo_root="/wt", limit=50, skip=0)"#]
        );

        let mut pr = source(DiffMode::PrDiff);
        pr.pr_number = Some(7);
        let (commits, all_loaded) = history_commits(&git, &pr, &[commit("p1", false)]);
        assert_eq!(hashes(&commits), ["p1"]);
        assert!(all_loaded);
        assert_eq!(git.calls().len(), 1, "the PR's list needs no git call");
    }

    #[test]
    fn a_later_page_from_the_pr_diff_logs_the_pr_head() {
        let git = FakeGit::default().with_log_range(Ok(Vec::new()));
        let mut pr = source(DiffMode::PrDiff);
        pr.pr_head_ref = Some("refs/er/pr/7/head");
        pr.checkout_root = Some("/wt");
        assert!(more_commits(&git, &pr, 50).is_empty());
        assert_eq!(
            git.calls(),
            [
                r#"log_range(from="main", to="refs/er/pr/7/head", repo_root="/repo", limit=50, skip=50)"#
            ]
        );
    }

    #[test]
    fn the_scroller_lists_ten_commits_from_the_first_source_that_has_them() {
        let many: Vec<CommitInfo> = (0..12).map(|n| commit(&format!("h{n}"), true)).collect();
        let git = FakeGit::default()
            .with_log_range(Ok(Vec::new()))
            .with_log_head(Ok(vec![commit("head", true)]));
        let plain = source(DiffMode::Branch);
        let listed = scroller_commits(&git, &plain, Some(&many), &[]);
        assert_eq!(listed.len(), SCROLLER_LIMIT);
        assert_eq!(listed[0].hash, "h0");

        let mut pr = source(DiffMode::Branch);
        pr.pr_number = Some(7);
        assert_eq!(
            hashes(&scroller_commits(&git, &pr, None, &many[..2])),
            ["h0", "h1"]
        );
        assert!(git.calls().is_empty(), "{:?}", git.calls());

        assert_eq!(hashes(&scroller_commits(&git, &plain, None, &[])), ["head"]);
        assert_eq!(
            git.calls(),
            [
                r#"log_range(from="main", to="feature", repo_root="/repo", limit=10, skip=0)"#,
                r#"log_head(repo_root="/repo", limit=10)"#,
            ]
        );
    }

    #[test]
    fn the_scroller_rows_read_the_diffstat_and_the_unpushed_set() {
        let git = FakeGit::default()
            .with_commit_shortstats([("u1".to_string(), (1, 9, 2))].into_iter().collect())
            .with_unpushed_shas(["k1".to_string()].into_iter().collect());
        let commits = vec![commit("k1", true), commit("u1", false), commit("u2", false)];
        let mut pr = source(DiffMode::Branch);
        pr.pr_head_ref = Some("refs/er/pr/7/head");
        let meta = commit_meta(&git, &pr, false, &commits);
        assert!(git
            .calls()
            .iter()
            .any(|c| c.contains(r#"pushed_refs=["refs/er/pr/7/head"]"#)));
        let rows = scroller_rows(commits.clone(), &meta);
        let stats: Vec<(Option<usize>, Option<usize>, bool)> = rows
            .iter()
            .map(|r| (r.additions, r.deletions, r.unpushed))
            .collect();
        assert_eq!(
            stats,
            [
                (Some(3), Some(1), true),
                (Some(9), Some(2), false),
                (None, None, false)
            ]
        );
        assert_eq!(rows[0].title, "subject k1");

        let listed = commit_meta(&git, &pr, true, &commits);
        assert!(listed.unpushed.is_empty(), "a listed commit is pushed");
    }

    #[test]
    fn a_pr_review_tab_lists_githubs_commits_in_every_view() {
        let mut pr = source(DiffMode::Branch);
        pr.pr_number = Some(7);
        assert!(listed_by_github(&pr, false));
        assert!(!listed_by_github(&pr, true), "History's own log");
        pr.local_branch_view = Some("pr/7");
        assert!(listed_by_github(&pr, true));
        assert!(!listed_by_github(&source(DiffMode::Branch), false));
    }
}
