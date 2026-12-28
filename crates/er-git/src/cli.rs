use crate::blame::{BlameRequest, LineAttribution};
use crate::error::GitError;
use crate::status::{CommitInfo, NumStat, Worktree};
use crate::tree::TreeFile;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Mutex, PoisonError};

const LINE_COUNT_PATHS_PER_LISTING: usize = 500;
const LINE_COUNT_CACHE_LIMIT: usize = 100_000;

// ADR 0155
static LINE_COUNTS: Mutex<BTreeMap<String, Option<u64>>> = Mutex::new(BTreeMap::new());

pub trait Git: Send + Sync {
    fn repo_root_cwd(&self) -> Result<String, GitError>;
    fn repo_root_in(&self, dir: &str) -> Result<String, GitError>;
    fn repo_root_at(&self, path: &str) -> Result<String, GitError>;
    fn current_branch(&self, repo_root: &str) -> Result<String, GitError>;
    fn detect_base_branch(&self, repo_root: &str) -> Result<String, GitError>;

    fn diff_raw(
        &self,
        mode: &str,
        base: &str,
        repo_root: &str,
        head_ref: Option<&str>,
    ) -> Result<String, GitError>;
    fn diff_raw_file(
        &self,
        mode: &str,
        base: &str,
        repo_root: &str,
        path: &str,
        context_lines: Option<usize>,
        head_ref: Option<&str>,
    ) -> Result<String, GitError>;
    fn diff_raw_range(&self, from: &str, to: &str, repo_root: &str) -> Result<String, GitError>;
    fn diff_checkout_against_base(&self, root: &str, base: &str) -> Result<String, GitError>;
    fn diff_against_branch(&self, root: &str, base: &str, branch: &str)
        -> Result<String, GitError>;
    fn diff_commit(&self, hash: &str, repo_root: &str) -> Result<String, GitError>;
    fn diff_conflicts(&self, repo_root: &str) -> Result<String, GitError>;
    fn unmerged_files(&self, repo_root: &str) -> Result<Vec<String>, GitError>;
    fn is_merge_in_progress(&self, repo_root: &str) -> bool;
    fn diff_shortstat(&self, repo_root: &str, staged: bool) -> (usize, usize, usize);

    fn stage_file(&self, repo_root: &str, file_path: &str) -> Result<(), GitError>;
    fn unstage_file(&self, repo_root: &str, file_path: &str) -> Result<(), GitError>;
    fn stage_all(&self, repo_root: &str) -> Result<(), GitError>;
    fn commit(&self, repo_root: &str, message: &str) -> Result<(), GitError>;
    fn push(&self, repo_root: &str) -> Result<String, GitError>;

    fn log_range(
        &self,
        from: &str,
        to: &str,
        repo_root: &str,
        limit: usize,
        skip: usize,
    ) -> Result<Vec<CommitInfo>, GitError>;
    fn log_head(&self, repo_root: &str, limit: usize) -> Result<Vec<CommitInfo>, GitError>;
    fn commit_shortstats(
        &self,
        repo_root: &str,
        shas: &[&str],
    ) -> HashMap<String, (usize, usize, usize)>;
    fn unpushed_shas(
        &self,
        repo_root: &str,
        head: &str,
        pushed_refs: &[&str],
        limit: usize,
    ) -> HashSet<String>;

    fn list_worktrees(&self, repo_root: &str) -> Result<Vec<Worktree>, GitError>;

    fn blob_oid(&self, root: &str, spec: &str) -> Result<String, GitError>;
    fn read_blob(&self, root: &str, spec: &str, max_bytes: usize) -> Result<Vec<u8>, GitError>;
    fn read_local_blob(
        &self,
        root: &str,
        spec: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, GitError>;
    fn paths_present_at(
        &self,
        root: &str,
        rev: &str,
        paths: &[String],
    ) -> Result<Vec<String>, GitError>;
    fn blob_oids_at(
        &self,
        root: &str,
        rev: &str,
        paths: &[String],
    ) -> Result<HashMap<String, String>, GitError>;
    fn regular_files_at(
        &self,
        root: &str,
        rev: &str,
        max_bytes: usize,
    ) -> Result<Vec<TreeFile>, GitError>;
    fn line_counts_at(
        &self,
        root: &str,
        rev: &str,
        paths: &[String],
    ) -> Result<HashMap<String, u64>, GitError>;
    fn diff_numstat(
        &self,
        root: &str,
        from: &str,
        to: &str,
        pathspecs: &[String],
    ) -> Result<Vec<NumStat>, GitError>;
    fn is_ancestor(&self, root: &str, a: &str, b: &str) -> Result<bool, GitError>;

    fn gitignored_paths(&self, repo_root: &str, paths: &[String]) -> HashSet<String>;

    fn blame_range(&self, request: &BlameRequest<'_>) -> Result<LineAttribution, GitError>;
    fn merge_base(&self, repo_root: &str, a: &str, b: &str) -> Result<String, GitError>;
    fn rev_parse_commit(&self, repo_root: &str, rev: &str) -> Result<String, GitError>;

    fn remote_url(&self, root: &str, name: &str) -> Result<String, GitError>;
    fn rev_parse_verify(&self, root: &str, rev: &str) -> Result<Option<String>, GitError>;
    fn fetch(&self, root: &str, args: &[&str]) -> Result<(), GitError>;
    fn update_ref(&self, root: &str, name: &str, target: &str) -> Result<(), GitError>;
    fn diff_revs(&self, root: &str, revs: &[&str]) -> Result<String, GitError>;
    fn shallow_clone(&self, url: &str, dest: &str) -> Result<(), GitError>;

    fn show_ref_verify(&self, root: &str, refname: &str) -> Result<bool, GitError>;
    fn current_branch_show(&self, root: &str) -> Result<String, GitError>;
    fn for_each_ref(
        &self,
        root: &str,
        format: &str,
        sort: Option<&str>,
        pattern: &str,
    ) -> Result<String, GitError>;
    fn ls_remote(&self, root: &str, remote: &str, refname: &str) -> Result<String, GitError>;
    fn config_get_regexp(&self, root: &str, pattern: &str) -> Result<String, GitError>;
    fn config_list_all(&self, root: &str) -> Result<String, GitError>;
    fn rev_list_count(&self, root: &str, range: &str) -> Result<String, GitError>;
    fn branch_merged(&self, root: &str, base: &str) -> Result<String, GitError>;
}

#[derive(Debug, Clone, Copy)]
pub struct CliGit;

impl Git for CliGit {
    fn repo_root_cwd(&self) -> Result<String, GitError> {
        crate::status::get_repo_root()
    }

    fn repo_root_in(&self, dir: &str) -> Result<String, GitError> {
        crate::status::get_repo_root_in(dir)
    }

    fn repo_root_at(&self, path: &str) -> Result<String, GitError> {
        crate::status::get_repo_root_at(path)
    }

    fn current_branch(&self, repo_root: &str) -> Result<String, GitError> {
        crate::status::get_current_branch_in(repo_root)
    }

    fn detect_base_branch(&self, repo_root: &str) -> Result<String, GitError> {
        crate::status::detect_base_branch_in(repo_root)
    }

    fn diff_raw(
        &self,
        mode: &str,
        base: &str,
        repo_root: &str,
        head_ref: Option<&str>,
    ) -> Result<String, GitError> {
        crate::status::git_diff_raw(mode, base, repo_root, head_ref)
    }

    fn diff_raw_file(
        &self,
        mode: &str,
        base: &str,
        repo_root: &str,
        path: &str,
        context_lines: Option<usize>,
        head_ref: Option<&str>,
    ) -> Result<String, GitError> {
        crate::status::git_diff_raw_file(mode, base, repo_root, path, context_lines, head_ref)
    }

    fn diff_raw_range(&self, from: &str, to: &str, repo_root: &str) -> Result<String, GitError> {
        crate::status::git_diff_raw_range(from, to, repo_root)
    }

    fn diff_checkout_against_base(&self, root: &str, base: &str) -> Result<String, GitError> {
        crate::status::git_diff_checkout_against_base(root, base)
    }

    fn diff_against_branch(
        &self,
        root: &str,
        base: &str,
        branch: &str,
    ) -> Result<String, GitError> {
        crate::status::git_diff_against_branch(root, base, branch)
    }

    fn diff_commit(&self, hash: &str, repo_root: &str) -> Result<String, GitError> {
        crate::status::git_diff_commit(hash, repo_root)
    }

    fn diff_conflicts(&self, repo_root: &str) -> Result<String, GitError> {
        crate::status::git_diff_conflicts(repo_root)
    }

    fn unmerged_files(&self, repo_root: &str) -> Result<Vec<String>, GitError> {
        crate::status::unmerged_files(repo_root)
    }

    fn is_merge_in_progress(&self, repo_root: &str) -> bool {
        crate::status::is_merge_in_progress(repo_root)
    }

    fn diff_shortstat(&self, repo_root: &str, staged: bool) -> (usize, usize, usize) {
        crate::status::diff_shortstat(repo_root, staged)
    }

    fn stage_file(&self, repo_root: &str, file_path: &str) -> Result<(), GitError> {
        crate::status::git_stage_file(repo_root, file_path)
    }

    fn unstage_file(&self, repo_root: &str, file_path: &str) -> Result<(), GitError> {
        crate::status::git_unstage_file(repo_root, file_path)
    }

    fn stage_all(&self, repo_root: &str) -> Result<(), GitError> {
        crate::status::git_stage_all(repo_root)
    }

    fn commit(&self, repo_root: &str, message: &str) -> Result<(), GitError> {
        crate::status::git_commit(repo_root, message)
    }

    fn push(&self, repo_root: &str) -> Result<String, GitError> {
        crate::status::git_push(repo_root)
    }

    fn log_range(
        &self,
        from: &str,
        to: &str,
        repo_root: &str,
        limit: usize,
        skip: usize,
    ) -> Result<Vec<CommitInfo>, GitError> {
        crate::status::git_log_range(from, to, repo_root, limit, skip)
    }

    fn log_head(&self, repo_root: &str, limit: usize) -> Result<Vec<CommitInfo>, GitError> {
        crate::status::git_log_head(repo_root, limit)
    }

    fn commit_shortstats(
        &self,
        repo_root: &str,
        shas: &[&str],
    ) -> HashMap<String, (usize, usize, usize)> {
        crate::status::git_commit_shortstats(repo_root, shas)
    }

    fn unpushed_shas(
        &self,
        repo_root: &str,
        head: &str,
        pushed_refs: &[&str],
        limit: usize,
    ) -> HashSet<String> {
        crate::status::git_unpushed_shas(repo_root, head, pushed_refs, limit)
    }

    fn list_worktrees(&self, repo_root: &str) -> Result<Vec<Worktree>, GitError> {
        crate::status::list_worktrees(repo_root)
    }

    fn blob_oid(&self, root: &str, spec: &str) -> Result<String, GitError> {
        crate::status::git_blob_oid(root, spec)
    }

    fn read_blob(&self, root: &str, spec: &str, max_bytes: usize) -> Result<Vec<u8>, GitError> {
        crate::status::git_read_blob(root, spec, max_bytes)
    }

    fn read_local_blob(
        &self,
        root: &str,
        spec: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, GitError> {
        crate::status::git_read_local_blob(root, spec, max_bytes)
    }

    fn paths_present_at(
        &self,
        root: &str,
        rev: &str,
        paths: &[String],
    ) -> Result<Vec<String>, GitError> {
        crate::status::git_paths_present_at(root, rev, paths)
    }

    fn blob_oids_at(
        &self,
        root: &str,
        rev: &str,
        paths: &[String],
    ) -> Result<HashMap<String, String>, GitError> {
        crate::status::git_blob_oids_at(root, rev, paths)
    }

    fn regular_files_at(
        &self,
        root: &str,
        rev: &str,
        max_bytes: usize,
    ) -> Result<Vec<TreeFile>, GitError> {
        crate::tree::git_regular_files_at(root, rev, max_bytes)
    }

    fn line_counts_at(
        &self,
        root: &str,
        rev: &str,
        paths: &[String],
    ) -> Result<HashMap<String, u64>, GitError> {
        if paths.is_empty()
            && self
                .rev_parse_verify(root, &format!("{rev}^{{tree}}"))?
                .is_none()
        {
            return Err(GitError::Failed {
                context: "Revision could not be listed".into(),
                stderr: String::new(),
            });
        }
        let mut oids = HashMap::new();
        for chunk in paths.chunks(LINE_COUNT_PATHS_PER_LISTING) {
            let entries = crate::status::git_tree_entries_at(root, rev, chunk)?;
            oids.extend(
                entries
                    .into_iter()
                    .filter(|entry| entry.kind == "blob")
                    .map(|entry| (entry.path, entry.oid)),
            );
        }
        let mut known: BTreeMap<&str, Option<u64>> = BTreeMap::new();
        let mut unread: HashSet<&str> = HashSet::new();
        {
            let cache = LINE_COUNTS.lock().unwrap_or_else(PoisonError::into_inner);
            for oid in oids.values() {
                match cache.get(oid) {
                    Some(lines) => {
                        known.insert(oid, *lines);
                    }
                    None => {
                        unread.insert(oid);
                    }
                }
            }
        }
        let unread: Vec<&str> = unread.into_iter().collect();
        let read = crate::status::git_line_counts_of_blobs(root, &unread)?;
        let counts = paths
            .iter()
            .filter_map(|path| {
                let oid = oids.get(path)?;
                let lines = read.get(oid).or_else(|| known.get(oid.as_str()))?;
                Some((path.clone(), (*lines)?))
            })
            .collect();
        let mut cache = LINE_COUNTS.lock().unwrap_or_else(PoisonError::into_inner);
        if cache.len() + read.len() > LINE_COUNT_CACHE_LIMIT {
            cache.clear();
        }
        cache.extend(read);
        Ok(counts)
    }

    fn diff_numstat(
        &self,
        root: &str,
        from: &str,
        to: &str,
        pathspecs: &[String],
    ) -> Result<Vec<NumStat>, GitError> {
        crate::status::git_diff_numstat(root, from, to, pathspecs)
    }

    fn is_ancestor(&self, root: &str, a: &str, b: &str) -> Result<bool, GitError> {
        crate::status::git_is_ancestor(root, a, b)
    }

    fn gitignored_paths(&self, repo_root: &str, paths: &[String]) -> HashSet<String> {
        crate::status::gitignored_paths(repo_root, paths)
    }

    fn blame_range(&self, request: &BlameRequest<'_>) -> Result<LineAttribution, GitError> {
        crate::blame::blame_range(request)
    }

    fn merge_base(&self, repo_root: &str, a: &str, b: &str) -> Result<String, GitError> {
        crate::blame::git_merge_base(repo_root, a, b)
    }

    fn rev_parse_commit(&self, repo_root: &str, rev: &str) -> Result<String, GitError> {
        crate::blame::git_rev_parse_commit(repo_root, rev)
    }

    fn remote_url(&self, root: &str, name: &str) -> Result<String, GitError> {
        crate::status::git_remote_url(root, name)
    }

    fn rev_parse_verify(&self, root: &str, rev: &str) -> Result<Option<String>, GitError> {
        crate::status::git_rev_parse_verify(root, rev)
    }

    fn fetch(&self, root: &str, args: &[&str]) -> Result<(), GitError> {
        crate::status::git_fetch(root, args)
    }

    fn update_ref(&self, root: &str, name: &str, target: &str) -> Result<(), GitError> {
        crate::status::git_update_ref(root, name, target)
    }

    fn diff_revs(&self, root: &str, revs: &[&str]) -> Result<String, GitError> {
        crate::status::git_diff_revs(root, revs)
    }

    fn shallow_clone(&self, url: &str, dest: &str) -> Result<(), GitError> {
        crate::status::git_shallow_clone(url, dest)
    }

    fn show_ref_verify(&self, root: &str, refname: &str) -> Result<bool, GitError> {
        crate::status::git_show_ref_verify(root, refname)
    }

    fn current_branch_show(&self, root: &str) -> Result<String, GitError> {
        crate::status::git_current_branch_show(root)
    }

    fn for_each_ref(
        &self,
        root: &str,
        format: &str,
        sort: Option<&str>,
        pattern: &str,
    ) -> Result<String, GitError> {
        crate::status::git_for_each_ref(root, format, sort, pattern)
    }

    fn ls_remote(&self, root: &str, remote: &str, refname: &str) -> Result<String, GitError> {
        crate::status::git_ls_remote(root, remote, refname)
    }

    fn config_get_regexp(&self, root: &str, pattern: &str) -> Result<String, GitError> {
        crate::status::git_config_get_regexp(root, pattern)
    }

    fn config_list_all(&self, root: &str) -> Result<String, GitError> {
        crate::status::git_config_list_all(root, &[])
    }

    fn rev_list_count(&self, root: &str, range: &str) -> Result<String, GitError> {
        crate::status::git_rev_list_count(root, range)
    }

    fn branch_merged(&self, root: &str, base: &str) -> Result<String, GitError> {
        crate::status::git_branch_merged(root, base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(root: &std::path::Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(root)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    fn repo_with_a_feature_commit() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q", "-b", "main"]);
        git(root, &["config", "user.email", "t@example.invalid"]);
        git(root, &["config", "user.name", "Tests"]);
        std::fs::write(root.join("f"), "one\n").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-q", "-m", "base"]);
        git(root, &["checkout", "-q", "-b", "feature"]);
        std::fs::write(root.join("f"), "one\ntwo\n").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-q", "-m", "change"]);
        dir
    }

    #[test]
    fn cli_git_diff_raw_equals_the_free_function() {
        let dir = repo_with_a_feature_commit();
        let root = dir.path().to_str().unwrap();
        let via_trait = CliGit.diff_raw("branch", "main", root, None).unwrap();
        let via_free = crate::status::git_diff_raw("branch", "main", root, None).unwrap();
        assert_eq!(via_trait, via_free);
        assert!(via_trait.contains("+two"), "{via_trait}");
    }

    #[test]
    fn remote_url_reads_origin() {
        let dir = repo_with_a_feature_commit();
        let root = dir.path();
        git(
            root,
            &["remote", "add", "origin", "git@example.invalid:o/r.git"],
        );
        assert_eq!(
            CliGit.remote_url(root.to_str().unwrap(), "origin").unwrap(),
            "git@example.invalid:o/r.git"
        );
    }

    #[test]
    fn rev_parse_verify_is_none_for_a_missing_ref() {
        let dir = repo_with_a_feature_commit();
        let root = dir.path().to_str().unwrap();
        assert!(CliGit.rev_parse_verify(root, "HEAD").unwrap().is_some());
        assert_eq!(
            CliGit
                .rev_parse_verify(root, "refs/heads/not-there")
                .unwrap(),
            None
        );
    }

    #[test]
    fn update_ref_points_a_ref_at_a_commit() {
        let dir = repo_with_a_feature_commit();
        let root = dir.path().to_str().unwrap();
        let head = CliGit.rev_parse_verify(root, "HEAD").unwrap().unwrap();

        CliGit.update_ref(root, "refs/er/test/head", &head).unwrap();

        assert_eq!(
            CliGit.rev_parse_verify(root, "refs/er/test/head").unwrap(),
            Some(head)
        );
    }

    #[test]
    fn diff_revs_three_dot_diffs_against_the_merge_base() {
        let dir = repo_with_a_feature_commit();
        let root = dir.path().to_str().unwrap();

        let raw = CliGit.diff_revs(root, &["main...HEAD"]).unwrap();

        assert!(raw.contains("+two"), "{raw}");
    }

    #[test]
    fn show_ref_verify_is_false_for_a_missing_branch() {
        let dir = repo_with_a_feature_commit();
        let root = dir.path().to_str().unwrap();

        assert!(CliGit.show_ref_verify(root, "refs/heads/feature").unwrap());
        assert!(!CliGit
            .show_ref_verify(root, "refs/heads/not-there")
            .unwrap());
    }

    #[test]
    fn current_branch_show_names_the_checked_out_branch() {
        let dir = repo_with_a_feature_commit();
        assert_eq!(
            CliGit
                .current_branch_show(dir.path().to_str().unwrap())
                .unwrap(),
            "feature"
        );
    }

    #[test]
    fn for_each_ref_returns_the_requested_format() {
        let dir = repo_with_a_feature_commit();
        let root = dir.path().to_str().unwrap();

        let names = CliGit
            .for_each_ref(root, "%(refname:short)", None, "refs/heads/")
            .unwrap();
        assert!(names.lines().any(|l| l == "feature"), "{names}");
        assert!(names.lines().any(|l| l == "main"), "{names}");
    }

    fn commit_at(root: &std::path::Path, date: &str, message: &str) {
        std::fs::write(root.join("f"), format!("{message}\n")).unwrap();
        git(root, &["add", "."]);
        let out = std::process::Command::new("git")
            .args(["-c", "commit.gpgsign=false", "commit", "-q", "-m", message])
            .current_dir(root)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
            .output()
            .unwrap();
        assert!(out.status.success(), "git commit: {out:?}");
    }

    #[test]
    fn for_each_ref_sorts_by_the_requested_key() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q", "-b", "main"]);
        git(root, &["config", "user.email", "t@example.invalid"]);
        git(root, &["config", "user.name", "Tests"]);
        commit_at(root, "2019-01-01 00:00:00 +0000", "base");
        git(root, &["checkout", "-q", "-b", "aaa"]);
        commit_at(root, "2020-01-01 00:00:00 +0000", "older");
        git(root, &["checkout", "-q", "main"]);
        git(root, &["checkout", "-q", "-b", "zzz"]);
        commit_at(root, "2020-06-01 00:00:00 +0000", "newer");

        let sorted = CliGit
            .for_each_ref(
                root.to_str().unwrap(),
                "%(refname:short)",
                Some("-committerdate"),
                "refs/heads/",
            )
            .unwrap();
        assert_eq!(
            sorted.lines().collect::<Vec<_>>(),
            ["zzz", "aaa", "main"],
            "{sorted}"
        );

        let unsorted = CliGit
            .for_each_ref(
                root.to_str().unwrap(),
                "%(refname:short)",
                None,
                "refs/heads/",
            )
            .unwrap();
        assert_eq!(
            unsorted.lines().collect::<Vec<_>>(),
            ["aaa", "main", "zzz"],
            "{unsorted}"
        );
    }

    #[test]
    fn config_get_regexp_lists_remote_urls() {
        let dir = repo_with_a_feature_commit();
        let root = dir.path();
        git(
            root,
            &["remote", "add", "origin", "git@example.invalid:o/r.git"],
        );

        let out = CliGit
            .config_get_regexp(root.to_str().unwrap(), r"^remote\..*\.url$")
            .unwrap();

        assert!(out.contains("remote.origin.url"), "{out}");
    }

    #[test]
    fn rev_list_count_counts_commits_in_a_range() {
        let dir = repo_with_a_feature_commit();
        let root = dir.path().to_str().unwrap();

        assert_eq!(CliGit.rev_list_count(root, "main..feature").unwrap(), "1");
    }

    #[test]
    fn branch_merged_lists_branches_merged_into_base() {
        let dir = repo_with_a_feature_commit();
        let root = dir.path();
        git(root, &["checkout", "-q", "main"]);
        git(root, &["merge", "--no-ff", "-m", "merge", "feature"]);

        let merged = CliGit
            .branch_merged(root.to_str().unwrap(), "main")
            .unwrap();

        assert!(merged.lines().any(|l| l.trim() == "feature"), "{merged}");
    }

    #[test]
    fn fetch_pulls_a_ref_from_a_local_origin() {
        let origin = repo_with_a_feature_commit();
        let dest = tempfile::tempdir().unwrap();
        git(dest.path(), &["init", "-q", "-b", "main"]);
        git(
            dest.path(),
            &["remote", "add", "origin", origin.path().to_str().unwrap()],
        );

        CliGit
            .fetch(
                dest.path().to_str().unwrap(),
                &["origin", "feature:refs/remotes/origin/feature"],
            )
            .unwrap();

        assert!(CliGit
            .rev_parse_verify(dest.path().to_str().unwrap(), "refs/remotes/origin/feature")
            .unwrap()
            .is_some());
    }

    #[test]
    fn ls_remote_asks_the_remote_for_one_ref() {
        let origin = repo_with_a_feature_commit();
        let dest = tempfile::tempdir().unwrap();
        git(dest.path(), &["init", "-q", "-b", "main"]);
        git(
            dest.path(),
            &["remote", "add", "origin", origin.path().to_str().unwrap()],
        );

        let out = CliGit
            .ls_remote(
                dest.path().to_str().unwrap(),
                "origin",
                "refs/heads/feature",
            )
            .unwrap();

        let mut parts = out.split_whitespace();
        assert_eq!(parts.next().map(str::len), Some(40), "{out}");
        assert_eq!(parts.next(), Some("refs/heads/feature"), "{out}");
        assert_eq!(parts.next(), None, "{out}");
    }

    fn commit_all(root: &std::path::Path, message: &str) -> String {
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", message]);
        git(root, &["rev-parse", "HEAD"])
    }

    fn write(root: &std::path::Path, path: &str, content: &[u8]) {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, content).unwrap();
    }

    fn ledger_repo() -> (tempfile::TempDir, String, String) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q", "-b", "main"]);
        git(root, &["config", "user.email", "t@northwind.test"]);
        git(root, &["config", "user.name", "Tests"]);
        write(root, "ledger/entry.rs", b"debit\ncredit\nbalance\nclose\n");
        write(root, "ledger/month end.md", b"close the books\n");
        write(root, "ledger/logo.bin", b"\0\x01northwind");
        let before = commit_all(root, "base");
        git(root, &["mv", "ledger/entry.rs", "ledger/posting.rs"]);
        write(
            root,
            "ledger/posting.rs",
            b"debit\ncredit\nbalance\nreopen\n",
        );
        write(
            root,
            "ledger/month end.md",
            b"close the books\nfile the return",
        );
        write(root, "ledger/logo.bin", b"\0\x02northwind");
        let after = commit_all(root, "change");
        (dir, before, after)
    }

    fn stat(path: &str, old_path: Option<&str>, added: u64, removed: u64) -> NumStat {
        NumStat {
            path: path.into(),
            old_path: old_path.map(Into::into),
            added,
            removed,
            binary: false,
        }
    }

    #[test]
    fn diff_numstat_reports_renames_binaries_and_paths_with_spaces() {
        let (dir, before, after) = ledger_repo();
        let root = dir.path().to_str().unwrap();

        let mut stats = CliGit.diff_numstat(root, &before, &after, &[]).unwrap();
        stats.sort_by(|a, b| a.path.cmp(&b.path));

        assert_eq!(
            stats,
            vec![
                NumStat {
                    binary: true,
                    ..stat("ledger/logo.bin", None, 0, 0)
                },
                stat("ledger/month end.md", None, 1, 0),
                stat("ledger/posting.rs", Some("ledger/entry.rs"), 1, 1),
            ]
        );
    }

    #[test]
    fn diff_numstat_is_limited_to_the_pathspecs() {
        let (dir, before, after) = ledger_repo();
        let root = dir.path().to_str().unwrap();

        let stats = CliGit
            .diff_numstat(root, &before, &after, &["ledger/month end.md".into()])
            .unwrap();

        assert_eq!(stats, vec![stat("ledger/month end.md", None, 1, 0)]);
    }

    #[test]
    fn diff_numstat_and_the_other_reads_fail_on_a_missing_commit() {
        let (dir, _, after) = ledger_repo();
        let root = dir.path().to_str().unwrap();
        let missing = "0123456789012345678901234567890123456789";

        for rev in [missing, "--output=stolen", ""] {
            assert!(CliGit.diff_numstat(root, rev, &after, &[]).is_err());
            assert!(CliGit.diff_numstat(root, &after, rev, &[]).is_err());
            assert!(CliGit.is_ancestor(root, rev, &after).is_err());
            assert!(CliGit
                .line_counts_at(root, rev, &["ledger/posting.rs".into()])
                .is_err());
            assert!(CliGit.line_counts_at(root, rev, &[]).is_err());
        }
    }

    #[test]
    fn line_counts_at_counts_text_blobs_at_the_revision() {
        let (dir, before, after) = ledger_repo();
        let root = dir.path().to_str().unwrap();
        let paths: Vec<String> = [
            "ledger/entry.rs",
            "ledger/month end.md",
            "ledger/logo.bin",
            "ledger/absent.rs",
        ]
        .map(String::from)
        .into();

        let old = CliGit.line_counts_at(root, &before, &paths).unwrap();
        let new = CliGit.line_counts_at(root, &after, &paths).unwrap();

        assert_eq!(
            old,
            HashMap::from([
                ("ledger/entry.rs".to_string(), 4),
                ("ledger/month end.md".to_string(), 1),
            ])
        );
        assert_eq!(new, HashMap::from([("ledger/month end.md".to_string(), 2)]));
    }

    #[test]
    fn line_counts_at_skips_a_directory_asked_for_alone() {
        let (dir, _, after) = ledger_repo();
        let root = dir.path().to_str().unwrap();

        let counts = CliGit
            .line_counts_at(root, &after, &["ledger".into()])
            .unwrap();

        assert_eq!(counts, HashMap::new());
        assert_eq!(
            CliGit.line_counts_at(root, &after, &[]).unwrap(),
            HashMap::new()
        );
    }

    #[test]
    fn line_counts_at_skips_a_submodule() {
        let (dir, _, after) = ledger_repo();
        let root = dir.path();
        let cacheinfo = format!("160000,{},vendor/kit", "1".repeat(40));
        git(root, &["update-index", "--add", "--cacheinfo", &cacheinfo]);
        git(root, &["commit", "-q", "-m", "submodule"]);
        let head = git(root, &["rev-parse", "HEAD"]);
        let root = root.to_str().unwrap();

        let stats = CliGit.diff_numstat(root, &after, &head, &[]).unwrap();
        let counts = CliGit
            .line_counts_at(
                root,
                &head,
                &["vendor/kit".into(), "ledger/month end.md".into()],
            )
            .unwrap();

        assert_eq!(stats, vec![stat("vendor/kit", None, 1, 0)]);
        assert_eq!(
            counts,
            HashMap::from([("ledger/month end.md".to_string(), 2)])
        );
    }

    #[test]
    fn line_counts_at_leaves_out_a_blob_over_the_size_cap() {
        let (dir, _, _) = ledger_repo();
        let root = dir.path();
        write(
            root,
            "ledger/export.csv",
            "1,debit\n".repeat(600_000).as_bytes(),
        );
        let head = commit_all(root, "export");
        let paths = [
            "ledger/export.csv".to_string(),
            "ledger/month end.md".to_string(),
        ];

        let counts = CliGit
            .line_counts_at(root.to_str().unwrap(), &head, &paths)
            .unwrap();

        assert_eq!(
            counts,
            HashMap::from([("ledger/month end.md".to_string(), 2)])
        );
    }

    #[test]
    fn diff_numstat_takes_git_pathspecs_and_literal_magic() {
        let (dir, before, after) = ledger_repo();
        let root = dir.path().to_str().unwrap();

        let glob = CliGit
            .diff_numstat(root, &before, &after, &["ledger/*.md".into()])
            .unwrap();
        let literal = CliGit
            .diff_numstat(root, &before, &after, &[":(literal)ledger/*.md".into()])
            .unwrap();

        assert_eq!(glob, vec![stat("ledger/month end.md", None, 1, 0)]);
        assert_eq!(literal, Vec::new());
    }

    #[test]
    fn line_counts_at_reads_each_blob_once() {
        let (dir, _, _) = ledger_repo();
        let root = dir.path();
        write(root, "ledger/once.txt", b"read once\nthen remembered\n");
        let head = commit_all(root, "once");
        let oid = git(root, &["rev-parse", "HEAD:ledger/once.txt"]);
        let root_path = root.to_str().unwrap();
        let paths = ["ledger/once.txt".to_string()];
        let first = CliGit.line_counts_at(root_path, &head, &paths).unwrap();

        let (fan, rest) = oid.split_at(2);
        std::fs::remove_file(root.join(".git/objects").join(fan).join(rest)).unwrap();

        assert_eq!(
            CliGit.line_counts_at(root_path, &head, &paths).unwrap(),
            first
        );
        assert_eq!(first.get("ledger/once.txt"), Some(&2));
    }

    #[test]
    fn is_ancestor_follows_history_one_way() {
        let (dir, before, after) = ledger_repo();
        let root = dir.path().to_str().unwrap();

        assert!(CliGit.is_ancestor(root, &before, &after).unwrap());
        assert!(CliGit.is_ancestor(root, &after, &after).unwrap());
        assert!(!CliGit.is_ancestor(root, &after, &before).unwrap());
    }
}
