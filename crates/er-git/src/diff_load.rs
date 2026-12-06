use crate::{FileStatus, Git};
use er_core::diff::{self as parse, DiffFile, DiffFileHeader};
use er_core::tab_identity::TabIdentity;
use std::collections::{HashMap, HashSet};

pub struct ConflictFiles {
    pub raw: String,
    pub files: Vec<DiffFile>,
    pub unresolved: usize,
    pub merge_active: bool,
}

pub fn conflict_files(git: &dyn Git, repo_root: &str) -> ConflictFiles {
    let merge_active = git.is_merge_in_progress(repo_root);
    let raw = git.diff_conflicts(repo_root).unwrap_or_default();
    let parsed = parse::parse_diff(&raw);
    let unmerged_paths: HashSet<String> = git
        .unmerged_files(repo_root)
        .unwrap_or_default()
        .into_iter()
        .collect();
    let mut seen: HashMap<String, DiffFile> = HashMap::new();
    for file in parsed {
        seen.insert(file.path.clone(), file);
    }
    let mut files: Vec<DiffFile> = seen
        .into_values()
        .map(|mut file| {
            if unmerged_paths.contains(&file.path) {
                file.status = FileStatus::Unmerged;
            }
            file
        })
        .collect();
    files.sort_by(|a, b| {
        let a_unmerged = a.status == FileStatus::Unmerged;
        let b_unmerged = b.status == FileStatus::Unmerged;
        match (a_unmerged, b_unmerged) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.path.cmp(&b.path),
        }
    });
    ConflictFiles {
        raw,
        files,
        unresolved: unmerged_paths.len(),
        merge_active,
    }
}

pub fn parse_lazy_file(
    git: &dyn Git,
    id: &TabIdentity<'_>,
    files: &mut [DiffFile],
    headers: &[DiffFileHeader],
    raw: Option<&str>,
    index: usize,
) -> bool {
    if let Some(file) = files.get(index) {
        if !file.hunks.is_empty() || file.compacted {
            return false;
        }
    }
    let path = files.get(index).map(|f| f.path.clone());
    let header_idx = path
        .as_ref()
        .and_then(|p| headers.iter().position(|h| h.path == *p));
    if let (Some(raw), Some(idx)) = (raw, header_idx) {
        let header = &headers[idx];
        let parsed = parse::parse_file_at_offset(raw, header);
        if !parsed.hunks.is_empty() {
            if let Some(file) = files.get_mut(index) {
                file.hunks = parsed.hunks;
                file.adds = parsed.adds;
                file.dels = parsed.dels;
            }
            return true;
        }
    }
    let fallback_path = if id.is_remote() {
        None
    } else {
        files
            .get(index)
            .filter(|file| file.adds + file.dels > 0)
            .map(|file| file.path.clone())
    };
    if let Some(path) = fallback_path {
        if let Ok(raw) = git.diff_raw_file(
            id.mode.git_mode(),
            id.base_branch,
            id.repo_root,
            &path,
            None,
            id.pr_head_ref,
        ) {
            let parsed = parse::parse_diff(&raw);
            if let Some(p) = parsed.into_iter().next() {
                if let Some(file) = files.get_mut(index) {
                    file.hunks = p.hunks;
                    file.adds = p.adds;
                    file.dels = p.dels;
                }
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use er_core::tab_identity::DiffMode;

    #[test]
    fn conflicts_list_each_file_once_with_the_unresolved_first() {
        let raw = "\
diff --git a/z.rs b/z.rs
--- a/z.rs
+++ b/z.rs
@@ -1 +1 @@
-z
+staged
diff --git a/b.rs b/b.rs
--- a/b.rs
+++ b/b.rs
@@ -1 +1 @@
-b
+b2
diff --git a/z.rs b/z.rs
--- a/z.rs
+++ b/z.rs
@@ -1,2 +1,2 @@
-z
+<<<<<<< ours
 tail
diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -1 +1 @@
-a
+a2
";
        let git = crate::FakeGit::default()
            .with_is_merge_in_progress(true)
            .with_diff_conflicts(Ok(raw.to_string()))
            .with_unmerged_files(Ok(vec!["z.rs".to_string()]));
        let conflicts = conflict_files(&git, "/repo");
        let listed: Vec<(&str, bool)> = conflicts
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.status == FileStatus::Unmerged))
            .collect();
        assert_eq!(listed, [("z.rs", true), ("a.rs", false), ("b.rs", false)]);
        let z = &conflicts.files[0];
        assert_eq!(z.hunks[0].lines.len(), 3, "the working-tree diff won");
        assert_eq!(conflicts.unresolved, 1);
        assert!(conflicts.merge_active);
        assert_eq!(conflicts.raw, raw);
    }

    const ONE_FILE: &str =
        "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-a\n+b\n";

    fn identity(remote: bool) -> TabIdentity<'static> {
        TabIdentity {
            repo_root: "/repo",
            current_branch: "feature",
            base_branch: "main",
            mode: DiffMode::Branch,
            tour_is_pr: false,
            remote_repo: remote.then_some("o/r"),
            pr_number: None,
            local_branch_view: None,
            pr_head_ref: None,
            checkout_root: None,
        }
    }

    fn stub(path: &str) -> DiffFile {
        DiffFile {
            path: path.to_string(),
            status: FileStatus::Modified,
            hunks: Vec::new(),
            adds: 1,
            dels: 1,
            compacted: false,
            raw_hunk_count: 0,
            similarity: None,
        }
    }

    const TWO_FILES: &str =
        "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-a\n+b\n\
diff --git a/b.rs b/b.rs\n--- a/b.rs\n+++ b/b.rs\n@@ -1,2 +1,2 @@\n-x\n+y\n-z\n+w\n";

    #[test]
    fn a_lazy_stub_parses_from_the_raw_diff_by_path() {
        let headers = parse::parse_diff_headers(TWO_FILES);
        assert_eq!(headers[0].path, "a.rs");
        let mut files = vec![stub("b.rs"), stub("a.rs")];
        let git = crate::FakeGit::default();
        for index in 0..2 {
            assert!(parse_lazy_file(
                &git,
                &identity(false),
                &mut files,
                &headers,
                Some(TWO_FILES),
                index
            ));
        }
        assert_eq!((files[0].adds, files[0].dels), (2, 2));
        assert_eq!((files[1].adds, files[1].dels), (1, 1));
        assert_eq!(files[0].hunks[0].lines.len(), 4);
        assert_eq!(files[1].hunks[0].lines.len(), 2);
        assert!(git.calls().is_empty());
    }

    #[test]
    fn a_parsed_or_compacted_file_has_nothing_to_do() {
        let headers = parse::parse_diff_headers(ONE_FILE);
        let mut files = parse::parse_diff(ONE_FILE);
        assert!(!parse_lazy_file(
            &crate::FakeGit::default(),
            &identity(false),
            &mut files,
            &headers,
            Some(ONE_FILE),
            0
        ));
        let mut compacted = vec![stub("a.rs")];
        compacted[0].compacted = true;
        assert!(!parse_lazy_file(
            &crate::FakeGit::default(),
            &identity(false),
            &mut compacted,
            &headers,
            Some(ONE_FILE),
            0
        ));
    }

    #[test]
    fn without_the_raw_diff_a_local_tab_reads_the_file_from_git_and_a_remote_tab_does_not() {
        let git = crate::FakeGit::default().with_diff_raw_file(Ok(ONE_FILE.to_string()));
        let mut local = vec![stub("a.rs")];
        assert!(parse_lazy_file(
            &git,
            &identity(false),
            &mut local,
            &[],
            None,
            0
        ));
        assert_eq!(local[0].hunks.len(), 1);
        assert_eq!(git.calls().len(), 1);

        let remote_git = crate::FakeGit::default().with_diff_raw_file(Ok(ONE_FILE.to_string()));
        let mut remote = vec![stub("a.rs")];
        assert!(parse_lazy_file(
            &remote_git,
            &identity(true),
            &mut remote,
            &[],
            None,
            0
        ));
        assert!(remote[0].hunks.is_empty());
        assert!(remote_git.calls().is_empty());
    }
}
