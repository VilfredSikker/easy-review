//! Watched-file snapshots: the last-seen copy of a watched file, kept under a
//! tab's `snapshots` directory so a later read can diff the file against it.
//!
//! A snapshot is a byte-for-byte copy of a file the user configured, with no
//! envelope and no version, so it is no registered kind; the scope audit
//! ignores `snapshots/**`. The store still owns the write, so no adapter
//! writes below a managed directory. The save copies from a source path and
//! takes no bytes, which keeps it clear of `er::store_bytes`.

use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Copy `rel_path` under `repo_root` to the same path under `snapshots_dir`.
///
/// The copy goes to a temporary and is renamed into place, so a crash
/// mid-copy cannot leave a truncated snapshot that a later read would diff
/// against. `rel_path` comes from user-configured glob patterns, so an
/// absolute path or a `..` component is refused.
pub fn save_snapshot(repo_root: &str, rel_path: &str, snapshots_dir: &str) -> io::Result<()> {
    let src = regular_file_within(repo_root, rel_path)?;
    let dst = join_within(snapshots_dir, rel_path)?;
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = snapshot_tmp_path(&dst);
    std::fs::copy(src, &tmp)?;
    if let Err(error) = std::fs::rename(&tmp, dst) {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }
    Ok(())
}

/// `<file>.tmp-snapshot.<pid>.<counter>` beside the destination: two saves of
/// one file must not share a temporary.
fn snapshot_tmp_path(dst: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nth = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = dst
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("snapshot");
    dst.with_file_name(format!("{name}.tmp-snapshot.{}.{nth}", std::process::id()))
}

fn regular_file_within(root: &str, rel_path: &str) -> io::Result<PathBuf> {
    let path = join_within(root, rel_path)?;
    let escapes = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Watched file path escapes its root: {rel_path}"),
        )
    };
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(escapes());
    };
    let parent = std::fs::canonicalize(parent)?;
    if !parent.starts_with(std::fs::canonicalize(root)?) {
        return Err(escapes());
    }
    let file = parent.join(name);
    if !std::fs::symlink_metadata(&file)?.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Watched file is not a regular file: {rel_path}"),
        ));
    }
    Ok(file)
}

/// The same check er-git makes on the read side, with the same message.
fn join_within(root: &str, rel_path: &str) -> io::Result<PathBuf> {
    let rel = Path::new(rel_path);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Watched file path escapes its root: {rel_path}"),
        ));
    }
    Ok(Path::new(root).join(rel))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs() -> (tempfile::TempDir, String, String) {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(repo.join("config")).unwrap();
        let snapshots = dir.path().join("snapshots");
        let repo = repo.to_string_lossy().into_owned();
        let snapshots = snapshots.to_string_lossy().into_owned();
        (dir, repo, snapshots)
    }

    fn temporaries(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp-snapshot."))
            .collect()
    }

    #[test]
    fn a_snapshot_lands_at_the_files_path_and_replaces_the_last() {
        let (_dir, repo, snapshots) = dirs();
        let file = Path::new(&repo).join("config/a.env");
        std::fs::write(&file, "A=1\n").unwrap();
        save_snapshot(&repo, "config/a.env", &snapshots).unwrap();
        let saved = Path::new(&snapshots).join("config/a.env");
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), "A=1\n");

        std::fs::write(&file, "B=2\n").unwrap();
        save_snapshot(&repo, "config/a.env", &snapshots).unwrap();
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), "B=2\n");
        let left = temporaries(&Path::new(&snapshots).join("config"));
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn a_path_out_of_the_root_is_refused() {
        let (dir, repo, snapshots) = dirs();
        std::fs::write(dir.path().join("outside.env"), "X=1\n").unwrap();
        for rel in ["../outside.env", "/etc/hosts"] {
            let error = save_snapshot(&repo, rel, &snapshots).unwrap_err();
            assert_eq!(
                error.to_string(),
                format!("Watched file path escapes its root: {rel}")
            );
        }
        assert!(!Path::new(&snapshots).exists(), "a refused save wrote");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_root_is_not_copied() {
        let (dir, repo, snapshots) = dirs();
        let secret = dir.path().join("secret.env");
        std::fs::write(&secret, "TOKEN=northwind\n").unwrap();
        std::os::unix::fs::symlink(&secret, Path::new(&repo).join("config/link.env")).unwrap();
        std::os::unix::fs::symlink(dir.path(), Path::new(&repo).join("up")).unwrap();
        for rel in ["config/link.env", "up/secret.env"] {
            assert!(save_snapshot(&repo, rel, &snapshots).is_err(), "{rel}");
        }
        assert!(!Path::new(&snapshots).exists(), "a refused save wrote");
    }

    #[test]
    fn a_failed_rename_leaves_no_temporary() {
        let (_dir, repo, snapshots) = dirs();
        std::fs::write(Path::new(&repo).join("a.env"), "A=1\n").unwrap();
        let blocker = Path::new(&snapshots).join("a.env");
        std::fs::create_dir_all(blocker.join("full")).unwrap();
        assert!(save_snapshot(&repo, "a.env", &snapshots).is_err());
        let left = temporaries(Path::new(&snapshots));
        assert!(left.is_empty(), "{left:?}");
    }
}
