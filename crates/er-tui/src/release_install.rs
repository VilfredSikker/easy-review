use anyhow::{anyhow, bail, Context, Result};
use std::path::Path;

pub fn replace_executable(target: &Path, new_bin: &Path) -> Result<()> {
    let dir = target
        .parent()
        .ok_or_else(|| anyhow!("{} has no parent directory", target.display()))?;
    let staged = tempfile::Builder::new()
        .prefix(".er-update-")
        .tempfile_in(dir)
        .with_context(|| format!("cannot write to {}", dir.display()))?;
    std::fs::copy(new_bin, staged.path())
        .with_context(|| format!("copy {} into {}", new_bin.display(), dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(staged.path(), std::fs::Permissions::from_mode(0o755))?;
    }
    staged.as_file().sync_all()?;
    let staged = staged.into_temp_path();
    runs_here(&staged)?;
    staged
        .persist(target)
        .map_err(|e| anyhow!("replace {}: {}", target.display(), e.error))?;
    Ok(())
}

fn runs_here(bin: &Path) -> Result<()> {
    let output = crate::os_launch::version_of(bin)
        .context("the downloaded er does not start on this machine; the installed one is kept")?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        let said = said.lines().next().unwrap_or_default();
        bail!(
            "the downloaded er does not run on this machine ({}); the installed one is kept. {said}",
            output.status
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    const RUNS: &str = "#!/bin/sh\nexit 0\n";

    #[cfg(unix)]
    #[test]
    fn a_binary_that_cannot_run_leaves_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("er");
        std::fs::write(&target, b"old").unwrap();
        let new_bin = dir.path().join("downloaded");
        for broken in [
            "#!/bin/sh\necho 'GLIBC_2.99 not found' >&2\nexit 127\n",
            "\u{7f}ELF not for this machine",
        ] {
            std::fs::write(&new_bin, broken).unwrap();

            let error = replace_executable(&target, &new_bin).unwrap_err();

            assert!(format!("{error:#}").contains("is kept"), "{error:#}");
            assert_eq!(std::fs::read(&target).unwrap(), b"old");
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn replace_swaps_contents_and_marks_executable() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("er");
        std::fs::write(&target, b"old").unwrap();
        let new_bin = dir.path().join("downloaded");
        std::fs::write(&new_bin, RUNS).unwrap();

        replace_executable(&target, &new_bin).unwrap();

        assert_eq!(std::fs::read_to_string(&target).unwrap(), RUNS);
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&target).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".er-update-"))
            .collect();
        assert!(leftovers.is_empty(), "staged temp file left behind");
    }

    #[cfg(unix)]
    #[test]
    fn replace_into_read_only_dir_fails_and_keeps_old_binary() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin_dir = dir.path().join("bin");
        std::fs::create_dir(&bin_dir).unwrap();
        let target = bin_dir.join("er");
        std::fs::write(&target, b"old").unwrap();
        let new_bin = dir.path().join("downloaded");
        std::fs::write(&new_bin, b"new").unwrap();
        std::fs::set_permissions(&bin_dir, std::fs::Permissions::from_mode(0o555)).unwrap();

        let err = replace_executable(&target, &new_bin).unwrap_err();

        std::fs::set_permissions(&bin_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(err.to_string().contains("cannot write to"), "{err}");
        assert_eq!(std::fs::read(&target).unwrap(), b"old");
    }
}
