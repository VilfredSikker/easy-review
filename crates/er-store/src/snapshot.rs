use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

// ADR 0217
const SNAPSHOT_LIMIT: u64 = 4 * 1024 * 1024;

// ADR 0097
pub fn save_snapshot(repo_root: &str, rel_path: &str, snapshots_dir: &str) -> io::Result<()> {
    let src = regular_file_within(repo_root, rel_path)?;
    let src_meta = std::fs::metadata(&src)?;
    let len = src_meta.len();
    if len > SNAPSHOT_LIMIT {
        return Err(too_large(rel_path, len));
    }
    let dst = join_within(snapshots_dir, rel_path)?;
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = snapshot_tmp_path(&dst);
    let copied = copy_at_most(&src, &tmp, rel_path)
        .and_then(|()| std::fs::set_permissions(&tmp, src_meta.permissions()))
        .and_then(|()| std::fs::rename(&tmp, dst));
    if copied.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    copied
}

fn copy_at_most(src: &Path, tmp: &Path, rel_path: &str) -> io::Result<()> {
    use std::io::Read;
    let mut reader = std::fs::File::open(src)?.take(SNAPSHOT_LIMIT + 1);
    let mut writer = std::fs::File::create(tmp)?;
    let copied = io::copy(&mut reader, &mut writer)?;
    if copied > SNAPSHOT_LIMIT {
        return Err(too_large(rel_path, copied));
    }
    Ok(())
}

fn too_large(rel_path: &str, len: u64) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "Watched file is too large to snapshot: {rel_path} ({len} bytes, limit {SNAPSHOT_LIMIT} bytes)"
        ),
    )
}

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
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Watched file path names no file: {rel_path}"),
        ));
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
    fn a_file_over_the_snapshot_limit_is_refused_and_copies_nothing() {
        let (_dir, repo, snapshots) = dirs();
        let file = std::fs::File::create(Path::new(&repo).join("config/dump.env")).unwrap();
        file.set_len(SNAPSHOT_LIMIT + 1).unwrap();

        let error = save_snapshot(&repo, "config/dump.env", &snapshots).unwrap_err();

        assert!(
            error.to_string().contains("too large to snapshot"),
            "{error}"
        );
        let saved = Path::new(&snapshots).join("config");
        assert!(!saved.join("dump.env").exists());
        if saved.exists() {
            assert!(temporaries(&saved).is_empty());
        }
    }

    #[test]
    fn a_file_at_the_snapshot_limit_is_copied() {
        let (_dir, repo, snapshots) = dirs();
        let file = std::fs::File::create(Path::new(&repo).join("config/full.env")).unwrap();
        file.set_len(SNAPSHOT_LIMIT).unwrap();

        save_snapshot(&repo, "config/full.env", &snapshots).unwrap();

        let saved = std::fs::metadata(Path::new(&snapshots).join("config/full.env")).unwrap();
        assert_eq!(saved.len(), SNAPSHOT_LIMIT);
    }

    #[cfg(unix)]
    #[test]
    fn a_snapshot_keeps_the_files_executable_bit() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, repo, snapshots) = dirs();
        let file = Path::new(&repo).join("config/run.sh");
        std::fs::write(&file, "echo ledger\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();

        save_snapshot(&repo, "config/run.sh", &snapshots).unwrap();

        let saved = std::fs::metadata(Path::new(&snapshots).join("config/run.sh")).unwrap();
        assert_eq!(saved.permissions().mode() & 0o777, 0o755);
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
