use er_core::diff::{parse_diff, DiffFile};
use er_core::tab_identity::DiffMode;
use er_git::history::HistorySource;
use er_git::Git;

#[derive(Debug, Default)]
pub struct CommitDiff {
    pub raw: String,
    pub files: Vec<DiffFile>,
    pub fetched_head: Option<String>,
    pub error: Option<String>,
}

pub fn commit_diff(git: &dyn Git, source: &HistorySource<'_>, hash: &str) -> CommitDiff {
    let mut fetched_head = None;
    let raw = match git.diff_commit(hash, source.repo_root) {
        Ok(raw) => Ok(raw),
        Err(first_err)
            if source.pr_number.is_some()
                && (source.local_branch_view.is_some()
                    || source.return_mode == DiffMode::PrDiff)
                && !source.is_remote =>
        {
            if let Some(pr_number) = source.pr_number {
                fetched_head = crate::fetch_pr_head(git, pr_number, source.repo_root).ok();
            }
            git.diff_commit(hash, source.repo_root)
                .map_err(|_| first_err)
        }
        Err(err) => Err(err),
    };
    match raw {
        Ok(raw) => CommitDiff {
            files: parse_diff(&raw),
            raw,
            fetched_head,
            error: None,
        },
        Err(err) => CommitDiff {
            fetched_head,
            error: Some(err.to_string()),
            ..CommitDiff::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_git::{FakeGit, GitError};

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

    fn failed() -> GitError {
        GitError::Failed {
            context: "git show".to_string(),
            stderr: "bad object".to_string(),
        }
    }

    #[test]
    fn a_commit_diff_parses_the_commit() {
        let raw = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-a\n+b\n";
        let git = FakeGit::default().with_diff_commit(Ok(raw.to_string()));
        let diff = commit_diff(&git, &source(DiffMode::Branch), "c1");
        assert_eq!(diff.raw, raw);
        let paths: Vec<&str> = diff.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["a.rs"]);
        assert_eq!(diff.error, None);
        assert_eq!(diff.fetched_head, None);
    }

    #[test]
    fn a_missing_commit_on_a_local_pr_fetches_the_pr_head_first() {
        let git = FakeGit::default()
            .with_diff_commit(Err(failed()))
            .with_fetch(Ok(()));
        let mut pr = source(DiffMode::PrDiff);
        pr.pr_number = Some(7);
        let diff = commit_diff(&git, &pr, "c1");
        assert_eq!(diff.fetched_head.as_deref(), Some("refs/er/pr/7/head"));
        assert!(diff.files.is_empty());
        assert_eq!(diff.error.as_deref(), Some("git show: bad object"));
        assert_eq!(git.calls().len(), 3, "diff, fetch, diff: {:?}", git.calls());

        let plain = FakeGit::default().with_diff_commit(Err(failed()));
        let diff = commit_diff(&plain, &source(DiffMode::Branch), "c1");
        assert_eq!(diff.fetched_head, None);
        assert_eq!(plain.calls().len(), 1);
    }
}
