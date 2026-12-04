//! The watched-file reads a front end runs off its loop: the list, the
//! snapshot diff and the content. Each only reads; a snapshot save or a
//! delete is a workspace command.

pub use er_engine::git::WatchedFile;

use er_git::Git;

/// What the diff view shows for a watched file in snapshot mode.
pub enum SnapshotDiff {
    Unchanged,
    Changed(Option<er_engine::git::DiffFile>),
    /// There was no snapshot yet.
    Created,
    /// The diff could not be read; the view shows the file's content.
    Unreadable,
}

/// The files `patterns` match under `root`, and the paths among them git does
/// not ignore.
pub fn scan(git: &dyn Git, root: &str, patterns: &[String]) -> (Vec<WatchedFile>, Vec<String>) {
    let files = er_git::discover_watched_files(root, patterns).unwrap_or_default();
    let paths: Vec<String> = files.iter().map(|file| file.path.clone()).collect();
    let ignored = git.gitignored_paths(root, &paths);
    let not_ignored = paths
        .into_iter()
        .filter(|path| !ignored.contains(path))
        .collect();
    (files, not_ignored)
}

/// `path`'s diff against its snapshot in `snapshots`.
pub fn snapshot_diff(root: &str, path: &str, snapshots: &str) -> SnapshotDiff {
    match er_git::read_watched_snapshot_diff(root, path, snapshots) {
        Ok(Some(raw)) if raw.is_empty() => SnapshotDiff::Unchanged,
        Ok(Some(raw)) => SnapshotDiff::Changed(er_engine::git::parse_diff(&raw).into_iter().next()),
        Ok(None) => SnapshotDiff::Created,
        Err(_) => SnapshotDiff::Unreadable,
    }
}

/// `path`'s text under `root`, or `None` for a binary file.
pub fn content(root: &str, path: &str) -> anyhow::Result<Option<String>> {
    er_git::read_watched_file_content(root, path)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use er_git::FakeGit;

    use super::*;

    fn write(dir: &Path, rel: &str, text: &str) {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
        }
        std::fs::write(path, text).unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn the_scan_lists_every_match_and_leaves_the_ignored_out() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        write(dir.path(), "notes/a.md", "a");
        write(dir.path(), "notes/b.md", "b");
        let root = dir.path().to_string_lossy().to_string();
        let ignored = std::iter::once("notes/b.md".to_string()).collect();
        let git = FakeGit::default().with_gitignored_paths(ignored);
        let (files, not_ignored) = scan(&git, &root, &["notes/**".to_string()]);
        let mut listed: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        listed.sort_unstable();
        assert_eq!(listed, ["notes/a.md", "notes/b.md"]);
        assert_eq!(not_ignored, ["notes/a.md"]);
    }

    #[test]
    fn the_snapshot_diff_tells_created_unchanged_and_changed_apart() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = dir.path().join("repo");
        let snapshots = dir.path().join("snapshots");
        write(&root, "a.md", "one\n");
        let (root, snapshots) = (root.to_string_lossy(), snapshots.to_string_lossy());
        assert!(matches!(
            snapshot_diff(&root, "a.md", &snapshots),
            SnapshotDiff::Created
        ));
        write(Path::new(&*snapshots), "a.md", "one\n");
        assert!(matches!(
            snapshot_diff(&root, "a.md", &snapshots),
            SnapshotDiff::Unchanged
        ));
        write(Path::new(&*root), "a.md", "two\n");
        assert!(matches!(
            snapshot_diff(&root, "a.md", &snapshots),
            SnapshotDiff::Changed(Some(_))
        ));
        assert!(matches!(
            snapshot_diff(&root, "../a.md", &snapshots),
            SnapshotDiff::Unreadable
        ));
    }
}
