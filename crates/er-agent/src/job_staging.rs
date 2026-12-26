use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

const DIFF_INPUTS: &[&str] = &[
    "diff-tmp",
    "diff-annotated",
    "review-files.txt",
    ".diff-tmp.sha256",
    er_core::review_md::REVIEW_MD_FILE,
    er_core::triage::CHANGE_FACTS_FILE,
];

const STALE_AFTER: Duration = Duration::from_hours(24);

#[derive(Debug)]
pub struct JobStaging {
    root: PathBuf,
}

impl JobStaging {
    pub fn create_in(staging_root: &Path) -> std::io::Result<Self> {
        static SWEPT: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        SWEPT.get_or_init(|| {
            let staging_root = staging_root.to_path_buf();
            std::thread::spawn(move || Self::sweep_stale_at(&staging_root));
        });
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let now = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_millis());
        let root = staging_root.join(format!("{}-{now}-{sequence}", std::process::id()));
        std::fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn path(&self) -> String {
        self.root.to_string_lossy().into_owned()
    }

    pub fn stage_file(&self, relative: &str, bytes: &[u8]) -> std::io::Result<()> {
        let path = Path::new(relative);
        if relative.is_empty()
            || !path
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("refused to stage the path {relative:?}"),
            ));
        }
        let path = self.root.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, bytes)
    }

    pub fn repoint_prompt(&self, prompt: &str, er_dir: &str) -> String {
        let from = crate::prompts::sanitize_for_shell(er_dir);
        let to = crate::prompts::sanitize_for_shell(&self.path());
        prompt.replace(&from, &to).replace(er_dir, &self.path())
    }

    pub fn stage_inputs(&self, er_dir: &str) -> std::io::Result<()> {
        let er_dir = Path::new(er_dir);
        for name in DIFF_INPUTS {
            let source = er_dir.join(name);
            if source.is_file() {
                std::fs::copy(&source, self.root.join(name))?;
            }
        }
        let tour_inputs = er_dir.join("tour-input");
        if tour_inputs.is_dir() {
            copy_dir(&tour_inputs, &self.root.join("tour-input"))?;
        }
        Ok(())
    }

    pub fn stage_scoped_inputs(
        &self,
        inputs: &er_core::prepared_diff::ScopedInputs,
    ) -> std::io::Result<()> {
        for (name, text) in inputs.files() {
            std::fs::write(self.root.join(name), text)?;
        }
        Ok(())
    }

    pub fn stage_update_inputs(&self, er_dir: &str, files: &[&str]) -> std::io::Result<()> {
        for name in files {
            let source = Path::new(er_dir).join(name);
            let Ok(bytes) = std::fs::read(&source) else {
                continue;
            };
            let payload = payload_only(&bytes);
            self.stage_file(name, &payload)?;
            self.stage_file(&format!(".base/{name}"), &payload)?;
        }
        Ok(())
    }

    fn sweep_stale_at(dir: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let now = SystemTime::now();
        for entry in entries.flatten() {
            let path = entry.path();
            let stale = entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|modified| now.duration_since(modified).ok())
                .is_some_and(|age| age > STALE_AFTER);
            if stale {
                let _ = std::fs::remove_dir_all(path);
            }
        }
    }
}

impl Drop for JobStaging {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn payload_only(bytes: &[u8]) -> Vec<u8> {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return bytes.to_vec();
    };
    let payload = value
        .as_object()
        .and_then(|object| object.get("payload"))
        .cloned();
    match payload {
        Some(payload) => serde_json::to_vec_pretty(&payload).unwrap_or_else(|_| bytes.to_vec()),
        None => bytes.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_staged_file_lands_at_its_path_and_cannot_leave_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let staging = JobStaging::create_in(&dir.path().join("staging")).unwrap();
        staging.stage_file("docs/adr/0001.md", b"why").unwrap();
        assert_eq!(
            std::fs::read(PathBuf::from(staging.path()).join("docs/adr/0001.md")).unwrap(),
            b"why"
        );
        for path in ["", "../x.md", "docs/../../x", "/etc/passwd", "./x.md"] {
            assert!(staging.stage_file(path, b"x").is_err(), "{path}");
        }
    }

    #[test]
    fn the_sweep_removes_only_stale_staging_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("staging");
        let old = staging.join("old");
        let fresh = staging.join("fresh");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&fresh).unwrap();
        let aged = SystemTime::now() - STALE_AFTER - Duration::from_secs(60);
        std::fs::File::open(&old)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(aged))
            .unwrap();

        JobStaging::sweep_stale_at(&staging);

        assert!(!old.exists(), "the stale directory survived the sweep");
        assert!(fresh.exists(), "the sweep removed a fresh directory");
    }

    #[test]
    fn an_entry_the_sweep_cannot_remove_does_not_stop_it_removing_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        let aged = SystemTime::now() - STALE_AFTER - Duration::from_secs(60);
        let unremovable = staging.join("not-a-dir");
        std::fs::write(&unremovable, "x").unwrap();
        let stale_dirs: Vec<PathBuf> = (0..4).map(|n| staging.join(format!("old-{n}"))).collect();
        for path in stale_dirs.iter().chain(std::iter::once(&unremovable)) {
            if path != &unremovable {
                std::fs::create_dir_all(path).unwrap();
            }
            std::fs::File::open(path)
                .unwrap()
                .set_times(std::fs::FileTimes::new().set_modified(aged))
                .unwrap();
        }

        JobStaging::sweep_stale_at(&staging);

        assert!(
            unremovable.exists(),
            "the entry the sweep cannot remove was removed"
        );
        for path in &stale_dirs {
            assert!(!path.exists(), "{} survived the sweep", path.display());
        }
    }

    #[test]
    fn the_printed_diff_hash_is_staged_for_providers_that_read_it_instead_of_hashing_the_diff() {
        let dir = tempfile::tempdir().unwrap();
        let bucket = dir.path().join("bucket");
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::write(bucket.join("diff-tmp"), "diff").unwrap();
        std::fs::write(bucket.join(".diff-tmp.sha256"), "abc123").unwrap();
        let staging = JobStaging::create_in(&dir.path().join("staging")).unwrap();

        staging.stage_inputs(bucket.to_str().unwrap()).unwrap();

        assert_eq!(
            std::fs::read_to_string(Path::new(&staging.path()).join(".diff-tmp.sha256")).unwrap(),
            "abc123"
        );
    }

    #[test]
    fn scoped_inputs_replace_the_bucket_diff_in_the_staging_only() {
        let dir = tempfile::tempdir().unwrap();
        let bucket = dir.path().join("bucket");
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::write(bucket.join("diff-tmp"), "full").unwrap();
        std::fs::write(bucket.join(".diff-tmp.sha256"), "full-hash").unwrap();
        let staging = JobStaging::create_in(&dir.path().join("staging")).unwrap();
        let narrowed = "diff --git a/a.rs b/a.rs\n+x\n";
        let inputs = er_core::prepared_diff::ScopedInputs::new(narrowed, &["a.rs".to_string()]);

        staging.stage_inputs(bucket.to_str().unwrap()).unwrap();
        staging.stage_scoped_inputs(&inputs).unwrap();

        let staged = Path::new(&staging.path()).to_path_buf();
        let read = |name: &str| std::fs::read_to_string(staged.join(name)).unwrap();
        assert_eq!(read("diff-tmp"), narrowed);
        assert_eq!(read(".diff-tmp.sha256"), inputs.diff_hash());
        assert_eq!(read("review-files.txt"), "a.rs\n");
        assert!(read("diff-annotated").contains("+x"));
        assert_eq!(
            std::fs::read_to_string(bucket.join("diff-tmp")).unwrap(),
            "full"
        );
    }

    #[test]
    fn dropping_the_staging_removes_its_directory() {
        let dir = tempfile::tempdir().unwrap();
        let staging = JobStaging::create_in(&dir.path().join("staging")).unwrap();
        let path = PathBuf::from(staging.path());
        assert!(path.is_dir());

        drop(staging);

        assert!(!path.exists(), "the staging directory outlived its job");
    }

    #[test]
    fn two_stagings_in_one_root_get_their_own_directories() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("staging");
        let first = JobStaging::create_in(&root).unwrap();
        let second = JobStaging::create_in(&root).unwrap();

        assert_ne!(first.path(), second.path());
        assert!(Path::new(&first.path()).starts_with(&root));
    }

    #[test]
    fn staging_copies_the_prepared_diff_inputs_and_the_tour_input() {
        let dir = tempfile::tempdir().unwrap();
        let bucket = dir.path().join("bucket");
        std::fs::create_dir_all(bucket.join("tour-input/nested")).unwrap();
        for name in DIFF_INPUTS {
            std::fs::write(bucket.join(name), name).unwrap();
        }
        std::fs::write(bucket.join("review.json"), "{}").unwrap();
        std::fs::write(bucket.join("tour-input/nested/a.txt"), "a").unwrap();
        let staging = JobStaging::create_in(&dir.path().join("staging")).unwrap();

        staging.stage_inputs(bucket.to_str().unwrap()).unwrap();

        let staged = Path::new(&staging.path()).to_path_buf();
        for name in DIFF_INPUTS {
            assert_eq!(std::fs::read_to_string(staged.join(name)).unwrap(), *name);
        }
        assert_eq!(
            std::fs::read_to_string(staged.join("tour-input/nested/a.txt")).unwrap(),
            "a"
        );
        assert!(
            !staged.join("review.json").exists(),
            "an artifact the job does not read crossed into staging"
        );
    }

    #[test]
    fn the_base_branch_rules_and_the_change_facts_are_staged_when_the_bucket_has_them() {
        let dir = tempfile::tempdir().unwrap();
        let bucket = dir.path().join("bucket");
        std::fs::create_dir_all(&bucket).unwrap();
        let staged_after = |names: &[&str]| {
            for name in names {
                std::fs::write(bucket.join(name), name).unwrap();
            }
            let staging = JobStaging::create_in(&dir.path().join("staging")).unwrap();
            staging.stage_inputs(bucket.to_str().unwrap()).unwrap();
            ["review-md.md", "change-facts.md"]
                .map(|name| std::fs::read_to_string(Path::new(&staging.path()).join(name)).ok())
        };

        assert_eq!(staged_after(&[]), [None, None]);
        assert_eq!(
            staged_after(&["review-md.md", "change-facts.md"]),
            [
                Some("review-md.md".to_string()),
                Some("change-facts.md".to_string())
            ]
        );
    }

    #[test]
    fn an_update_input_in_a_subdirectory_is_staged_beside_its_base_copy() {
        let dir = tempfile::tempdir().unwrap();
        let bucket = dir.path().join("bucket");
        std::fs::create_dir_all(bucket.join("scoped")).unwrap();
        std::fs::write(bucket.join("scoped/general.json"), r#"{"version":1}"#).unwrap();
        let staging = JobStaging::create_in(&dir.path().join("staging")).unwrap();

        staging
            .stage_update_inputs(bucket.to_str().unwrap(), &["scoped/general.json"])
            .unwrap();

        for name in ["scoped/general.json", ".base/scoped/general.json"] {
            assert_eq!(
                std::fs::read_to_string(Path::new(&staging.path()).join(name)).unwrap(),
                r#"{"version":1}"#
            );
        }
    }

    #[test]
    fn an_update_input_is_staged_twice_as_its_payload_and_a_missing_one_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let bucket = dir.path().join("bucket");
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::write(
            bucket.join("notes.json"),
            r#"{"kind":"notes","version":1,"payload":{"version":1,"notes":[]}}"#,
        )
        .unwrap();
        std::fs::write(bucket.join("plain.json"), r#"{"version":1}"#).unwrap();
        let staging = JobStaging::create_in(&dir.path().join("staging")).unwrap();

        staging
            .stage_update_inputs(
                bucket.to_str().unwrap(),
                &["notes.json", "plain.json", "missing.json"],
            )
            .unwrap();

        let staged = Path::new(&staging.path()).to_path_buf();
        for name in ["notes.json", ".base/notes.json"] {
            let value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(staged.join(name)).unwrap()).unwrap();
            assert_eq!(value, serde_json::json!({"version":1,"notes":[]}), "{name}");
        }
        assert_eq!(
            std::fs::read_to_string(staged.join("plain.json")).unwrap(),
            r#"{"version":1}"#
        );
        assert!(!staged.join("missing.json").exists());
        assert!(!staged.join(".base/missing.json").exists());
    }

    #[test]
    fn a_repointed_prompt_names_the_staging_dir_in_its_quoted_and_raw_forms() {
        let dir = tempfile::tempdir().unwrap();
        let staging = JobStaging::create_in(&dir.path().join("Application Support")).unwrap();
        let er_dir = "/data/my bucket";
        let quoted = crate::prompts::sanitize_for_shell(er_dir);
        let prompt = format!("read {quoted}/diff-tmp, then write {er_dir}/review.json");

        let repointed = staging.repoint_prompt(&prompt, er_dir);

        let staged_quoted = crate::prompts::sanitize_for_shell(&staging.path());
        assert_eq!(
            repointed,
            format!(
                "read {staged_quoted}/diff-tmp, then write {}/review.json",
                staging.path()
            )
        );
        assert!(!repointed.contains(er_dir));
    }
}
