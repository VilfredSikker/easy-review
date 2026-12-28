use std::time::SystemTime;

use crate::{FileStatus, Git};
use er_core::diff::DiffFile;
use er_core::preview_key::{has_preview, DiskStat, PreviewStamps, StampSource};
use er_core::tab_identity::DiffMode;

pub fn capture_stamps<'f>(
    git: &dyn Git,
    files: impl IntoIterator<Item = &'f DiffFile>,
    source: &StampSource<'_>,
) -> PreviewStamps {
    let root = source.checkout_root.unwrap_or(source.repo_root);
    let mut stamps = PreviewStamps::default();
    let on_disk = !source.is_remote || source.checkout_root.is_some();
    for file in files {
        let meta = std::fs::metadata(format!("{}/{}", root, file.path)).ok();
        let modified = meta.as_ref().and_then(|m| m.modified().ok());
        stamps.mtimes.insert(
            file.path.clone(),
            modified.unwrap_or(SystemTime::UNIX_EPOCH),
        );
        if let (true, Some(meta), Some(modified)) =
            (on_disk, meta.filter(|m| m.is_file()), modified)
        {
            stamps.on_disk.insert(
                file.path.clone(),
                DiskStat {
                    modified,
                    size: meta.len(),
                },
            );
        }
        if source.is_remote || !has_preview(&file.path) {
            continue;
        }
        let FileStatus::Renamed(old_path) = &file.status else {
            continue;
        };
        let spec = if source.mode == DiffMode::Staged && !source.committed_unpushed {
            format!("HEAD:{old_path}")
        } else {
            format!("{}:{}", source.revision.unwrap_or("HEAD"), file.path)
        };
        if let Ok(oid) = git.blob_oid(root, &spec) {
            stamps.blob_ids.insert(file.path.clone(), oid);
        }
    }
    stamps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeGit;

    fn renamed(path: &str, old: &str) -> DiffFile {
        DiffFile {
            path: path.to_string(),
            status: FileStatus::Renamed(old.to_string()),
            hunks: Vec::new(),
            adds: 0,
            dels: 0,
            compacted: false,
            raw_hunk_count: 0,
            similarity: Some(100),
        }
    }

    fn source(root: &str, mode: DiffMode) -> StampSource<'_> {
        StampSource {
            repo_root: root,
            checkout_root: None,
            is_remote: false,
            mode,
            committed_unpushed: false,
            revision: None,
        }
    }

    #[test]
    fn an_unreadable_file_stamps_the_epoch() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let file = renamed("missing.rs", "old.rs");
        let stamps = capture_stamps(
            &FakeGit::default(),
            [&file],
            &source(root, DiffMode::Branch),
        );
        assert_eq!(stamps.mtimes["missing.rs"], SystemTime::UNIX_EPOCH);
        assert!(stamps.blob_ids.is_empty());
    }

    #[test]
    fn a_renamed_previewable_file_reads_its_blob_at_the_revision_or_the_old_path_when_staged() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        std::fs::write(dir.path().join("new.md"), "x").unwrap();
        let file = renamed("new.md", "old.md");

        let git = FakeGit::default().with_blob_oid(Ok("abc".to_string()));
        let mut src = source(root, DiffMode::Branch);
        src.revision = Some("feature");
        let stamps = capture_stamps(&git, [&file], &src);
        assert_ne!(stamps.mtimes["new.md"], SystemTime::UNIX_EPOCH);
        assert_eq!(stamps.blob_ids["new.md"], "abc");
        assert!(
            git.calls()[0].contains("feature:new.md"),
            "{:?}",
            git.calls()
        );

        let staged_git = FakeGit::default().with_blob_oid(Ok("def".to_string()));
        capture_stamps(&staged_git, [&file], &source(root, DiffMode::Staged));
        assert!(
            staged_git.calls()[0].contains("HEAD:old.md"),
            "{:?}",
            staged_git.calls()
        );

        let mut committed = source(root, DiffMode::Staged);
        committed.committed_unpushed = true;
        let committed_git = FakeGit::default().with_blob_oid(Ok("ghi".to_string()));
        capture_stamps(&committed_git, [&file], &committed);
        assert!(
            committed_git.calls()[0].contains("HEAD:new.md"),
            "{:?}",
            committed_git.calls()
        );
    }

    #[test]
    fn a_remote_tab_and_a_file_with_no_preview_read_no_blob() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let git = FakeGit::default().with_blob_oid(Ok("abc".to_string()));

        let mut remote = source(root, DiffMode::PrDiff);
        remote.is_remote = true;
        capture_stamps(&git, [&renamed("new.md", "old.md")], &remote);
        capture_stamps(
            &git,
            [&renamed("new.rs", "old.rs")],
            &source(root, DiffMode::Branch),
        );
        assert!(git.calls().is_empty(), "{:?}", git.calls());
    }

    #[test]
    fn a_checked_out_branch_view_stats_its_working_tree() {
        let repo = tempfile::tempdir().unwrap();
        let checkout = tempfile::tempdir().unwrap();
        std::fs::write(checkout.path().join("live.rs"), "x").unwrap();
        let file = renamed("live.rs", "old.rs");
        let mut src = source(repo.path().to_str().unwrap(), DiffMode::Branch);
        src.checkout_root = checkout.path().to_str();
        let stamps = capture_stamps(&FakeGit::default(), [&file], &src);
        assert_ne!(stamps.mtimes["live.rs"], SystemTime::UNIX_EPOCH);
    }

    #[test]
    fn a_local_file_records_its_size_and_a_remote_one_without_a_checkout_records_none() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        std::fs::write(dir.path().join("ledger.rs"), "12345").unwrap();
        let here = renamed("ledger.rs", "old.rs");
        let gone = renamed("gone.rs", "old.rs");

        let local = capture_stamps(
            &FakeGit::default(),
            [&here, &gone],
            &source(root, DiffMode::Branch),
        );
        assert_eq!(local.on_disk["ledger.rs"].size, 5);
        assert_eq!(
            local.on_disk["ledger.rs"].modified,
            local.mtimes["ledger.rs"]
        );
        assert!(!local.on_disk.contains_key("gone.rs"));

        let mut remote = source(root, DiffMode::PrDiff);
        remote.is_remote = true;
        let remote = capture_stamps(&FakeGit::default(), [&here], &remote);
        assert!(remote.on_disk.is_empty());
    }
}
