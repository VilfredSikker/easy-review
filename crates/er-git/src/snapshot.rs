//! The read side of watched-file snapshots. er-store writes a snapshot; this
//! module only diffs a file against one, so er-git owns nothing below a
//! managed directory.

use std::process::Command;

use crate::error::{invalid, spawn_error, GitError};
use crate::status::join_within;

/// Diff a watched file against its snapshot using `git diff --no-index`.
/// Writes nothing: with no snapshot yet it answers `None`.
///
/// `snapshots_dir` is the absolute path to the snapshots directory (e.g. from
/// `tab.er_root.snapshots_dir()`).
pub fn read_watched_snapshot_diff(
    repo_root: &str,
    rel_path: &str,
    snapshots_dir: &str,
) -> Result<Option<String>, GitError> {
    let current_path = join_within(repo_root, rel_path).map_err(|e| invalid(e.to_string()))?;
    let snapshot_path = join_within(snapshots_dir, rel_path).map_err(|e| invalid(e.to_string()))?;
    if !snapshot_path.exists() {
        return Ok(None);
    }

    let unified_arg = format!("--unified={}", crate::DEFAULT_CONTEXT_LINES);
    let output = Command::new("git")
        .args([
            "diff",
            "--no-index",
            &unified_arg,
            "--no-color",
            "--no-ext-diff",
        ])
        .arg(&snapshot_path)
        .arg(&current_path)
        .current_dir(repo_root)
        .output()
        .map_err(|e| spawn_error("Failed to run git diff --no-index", e))?;

    let raw = String::from_utf8_lossy(&output.stdout).to_string();
    if raw.is_empty() {
        return Ok(Some(String::new())); // No changes since snapshot
    }

    Ok(Some(raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With no snapshot yet the read answers `None` and saves none.
    #[test]
    fn a_snapshot_read_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_string_lossy().into_owned();
        let snapshots = dir.path().join("snapshots");
        let snapshots = snapshots.to_string_lossy().into_owned();
        std::fs::write(dir.path().join("a.env"), "A=1\n").unwrap();
        let read = read_watched_snapshot_diff(&root, "a.env", &snapshots).unwrap();
        assert_eq!(read, None);
        assert!(
            !dir.path().join("snapshots/a.env").exists(),
            "the read saved"
        );
    }
}
