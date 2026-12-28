use std::io;
use std::path::Path;
use std::sync::Mutex;

use er_core::change_facts::{render_change_facts, RepoRules};
use er_core::diff::parse_diff_headers;
use er_core::hash::compute_diff_hash;
use er_core::prepared_diff::annotate_diff_raw;
use er_core::review_md::REVIEW_MD_FILE;
use er_core::triage::CHANGE_FACTS_FILE;

use crate::layout::store;
use crate::{ArtifactStore, RelPath, Scope};

const DIFF_TMP: &str = "diff-tmp";
const DIFF_ANNOTATED: &str = "diff-annotated";
const DIFF_TMP_MARKER: &str = ".diff-tmp.sha256";
const DIFF_ANNOTATED_MARKER: &str = ".diff-annotated.sha256";

static ARTIFACT_LOCK: Mutex<()> = Mutex::new(());

struct Bucket {
    store: ArtifactStore,
    scope: Scope,
}

impl Bucket {
    fn open(er_dir: &str) -> io::Result<Self> {
        Ok(Self {
            store: store(),
            scope: Scope::dir(er_dir).map_err(io::Error::other)?,
        })
    }

    fn read(&self, name: &str) -> io::Result<String> {
        self.store.read_scratch(&self.scope, &file(name)?)
    }

    fn exists(&self, name: &str) -> bool {
        file(name).is_ok_and(|file| self.store.scratch_len(&self.scope, &file).is_ok())
    }

    fn len(&self, name: &str) -> io::Result<u64> {
        self.store.scratch_len(&self.scope, &file(name)?)
    }

    fn write(&self, name: &str, text: &str) -> io::Result<()> {
        self.store.write_scratch(&self.scope, &file(name)?, text)
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        self.store.remove_scratch(&self.scope, &file(name)?)
    }

    fn atomic_write(&self, name: &str, content: &str) -> Result<(), String> {
        self.write(name, content)
            .map_err(|e| format!("Failed to write {name}: {e}"))
    }

    fn artifacts_current(&self, hash: &str) -> bool {
        self.exists(DIFF_TMP)
            && self.exists(DIFF_ANNOTATED)
            && self.marker_matches(DIFF_TMP_MARKER, hash)
            && self.marker_matches(DIFF_ANNOTATED_MARKER, hash)
    }

    fn marker_matches(&self, marker: &str, hash: &str) -> bool {
        self.read(marker)
            .map(|prev| prev.trim() == hash)
            .unwrap_or(false)
    }

    fn content_changed(&self, marker: &str, hash: &str, content_file: &str) -> bool {
        if !self.exists(content_file) {
            return true;
        }
        match self.read(marker) {
            Ok(prev) => prev.trim() != hash,
            Err(_) => true,
        }
    }
}

fn file(name: &str) -> io::Result<RelPath> {
    RelPath::new(name).map_err(io::Error::other)
}

pub fn tour_input_dir(er_dir: &str) -> String {
    Path::new(er_dir)
        .join("tour-input")
        .to_string_lossy()
        .into_owned()
}

pub fn ensure_diff_artifacts(er_dir: &str, raw: &str) -> Result<String, String> {
    let _guard = ARTIFACT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ensure_diff_artifacts_locked(er_dir, raw)
}

fn ensure_diff_artifacts_locked(er_dir: &str, raw: &str) -> Result<String, String> {
    let bucket = Bucket::open(er_dir)
        .and_then(|bucket| {
            bucket.store.create_bucket_dir(&bucket.scope)?;
            Ok(bucket)
        })
        .map_err(|e| format!("Failed to create {}: {e}", Path::new(er_dir).display()))?;
    let hash = compute_diff_hash(raw);

    if bucket.artifacts_current(&hash) {
        return Ok(hash);
    }

    if bucket.content_changed(DIFF_TMP_MARKER, &hash, DIFF_TMP) {
        bucket.atomic_write(DIFF_TMP, raw)?;
        let _ = bucket.write(DIFF_TMP_MARKER, &hash);
    }

    #[cfg(test)]
    tests::record_annotate_pass();
    let annotated = annotate_diff_raw(raw);
    if bucket.content_changed(DIFF_ANNOTATED_MARKER, &hash, DIFF_ANNOTATED) {
        bucket.atomic_write(DIFF_ANNOTATED, &annotated)?;
        let _ = bucket.write(DIFF_ANNOTATED_MARKER, &hash);
    }
    Ok(hash)
}

pub fn ensure_review_inputs(
    er_dir: &str,
    raw: &str,
    rules: RepoRules<'_>,
    review_md: Option<&str>,
) -> Result<String, String> {
    let _guard = ARTIFACT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let hash = ensure_diff_artifacts_locked(er_dir, raw)?;
    write_change_facts(er_dir, raw, rules)?;
    write_review_md(er_dir, review_md)?;
    Ok(hash)
}

pub fn write_change_facts(er_dir: &str, raw: &str, rules: RepoRules<'_>) -> Result<(), String> {
    let facts = render_change_facts(&parse_diff_headers(raw), rules);
    atomic_write(er_dir, CHANGE_FACTS_FILE, &facts)
}

pub fn write_review_md(er_dir: &str, text: Option<&str>) -> Result<(), String> {
    match text {
        Some(t) => atomic_write(er_dir, REVIEW_MD_FILE, t),
        None => Bucket::open(er_dir)
            .and_then(|bucket| bucket.remove(REVIEW_MD_FILE))
            .map_err(|e| format!("Failed to remove {REVIEW_MD_FILE}: {e}")),
    }
}

fn atomic_write(er_dir: &str, name: &str, content: &str) -> Result<(), String> {
    Bucket::open(er_dir)
        .map_err(|e| format!("Failed to write {name}: {e}"))?
        .atomic_write(name, content)
}

pub fn diff_tmp_hash(er_dir: &str) -> Option<String> {
    Bucket::open(er_dir)
        .and_then(|bucket| bucket.read(DIFF_TMP_MARKER))
        .ok()
        .map(|s| s.trim().to_string())
}

pub fn read_diff_tmp(er_dir: &str) -> Result<String, String> {
    let path = Path::new(er_dir).join(DIFF_TMP);
    Bucket::open(er_dir)
        .and_then(|bucket| bucket.read(DIFF_TMP))
        .map_err(|e| format!("read {}: {e}", path.display()))
}

pub fn diff_tmp_len(er_dir: &str) -> u64 {
    Bucket::open(er_dir)
        .and_then(|bucket| bucket.len(DIFF_TMP))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::root::with_test_storage_root;
    use er_core::change_facts::OwnedRepoRules;
    use er_core::file_kinds::FileKindRepoConfig;
    use er_core::risk_rules::{RiskRuleTable, RiskRules};
    use std::path::PathBuf;

    thread_local! {
        static ANNOTATE_PASSES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

    pub(super) fn record_annotate_pass() {
        ANNOTATE_PASSES.with(|c| c.set(c.get() + 1));
    }

    fn annotate_passes() -> u64 {
        ANNOTATE_PASSES.with(std::cell::Cell::get)
    }

    const FIXTURE_DIFF: &str = "diff --git a/src/foo.rs b/src/foo.rs\nindex 0000000..1111111 100644\n--- a/src/foo.rs\n+++ b/src/foo.rs\n@@ -1,2 +1,3 @@\n fn foo() {}\n+fn bar() {}\n-fn baz() {}\n fn qux() {}\n";

    fn in_bucket(f: impl FnOnce(&Path, &str)) {
        let temp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(temp.path()).unwrap();
        let bucket: PathBuf = root.join("repos/r/prs/pr-1");
        with_test_storage_root(&root, || f(&bucket, bucket.to_str().unwrap()));
    }

    fn current(er_dir: &str, hash: &str) -> bool {
        Bucket::open(er_dir).unwrap().artifacts_current(hash)
    }

    #[test]
    fn ensure_review_inputs_writes_and_clears_review_md() {
        in_bucket(|dir, er_dir| {
            let rules = OwnedRepoRules::default();
            ensure_review_inputs(er_dir, FIXTURE_DIFF, rules.as_rules(), Some("rules")).unwrap();
            let file = dir.join(REVIEW_MD_FILE);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "rules");
            ensure_review_inputs(er_dir, FIXTURE_DIFF, rules.as_rules(), None).unwrap();
            assert!(!file.exists());
        });
    }

    #[test]
    fn ensure_artifacts_writes_once_then_skips_identical_content() {
        in_bucket(|dir, er_dir| {
            let hash1 = ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
            let path = dir.join("diff-tmp");
            let mtime1 = std::fs::metadata(&path).unwrap().modified().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
            let hash2 = ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
            let mtime2 = std::fs::metadata(&path).unwrap().modified().unwrap();
            assert_eq!(hash1, hash2, "stable hash across calls");
            assert_eq!(
                mtime1, mtime2,
                "identical content must not rewrite diff-tmp"
            );
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                FIXTURE_DIFF,
                "content preserved"
            );
            assert_eq!(
                diff_tmp_hash(er_dir).as_deref(),
                Some(hash1.as_str()),
                "marker readable for MCP path"
            );
        });
    }

    #[test]
    fn ensure_artifacts_rewrites_when_content_changes_and_writes_annotated() {
        in_bucket(|dir, er_dir| {
            ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
            let changed = FIXTURE_DIFF.replace("fn bar() {}", "fn bar2() {}");
            ensure_diff_artifacts(er_dir, &changed).unwrap();
            assert_eq!(
                std::fs::read_to_string(dir.join("diff-tmp")).unwrap(),
                changed
            );
            let annotated = std::fs::read_to_string(dir.join("diff-annotated")).unwrap();
            assert!(annotated.starts_with("diff --git"), "annotated written");
            assert!(
                annotated.contains("[h0 L2] +fn bar2() {}"),
                "matches changed diff"
            );
        });
    }

    #[test]
    fn unchanged_diff_skips_the_annotation_pass() {
        in_bucket(|_, er_dir| {
            ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
            let after_first = annotate_passes();

            ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
            ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
            assert_eq!(
                annotate_passes(),
                after_first,
                "repeat calls on an unchanged diff must not rebuild the annotation"
            );

            let changed = FIXTURE_DIFF.replace("fn bar() {}", "fn bar2() {}");
            ensure_diff_artifacts(er_dir, &changed).unwrap();
            assert_eq!(
                annotate_passes(),
                after_first + 1,
                "a changed diff must be re-annotated"
            );
        });
    }

    #[test]
    fn artifacts_current_needs_both_markers_and_both_files() {
        in_bucket(|dir, er_dir| {
            let hash = ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
            let path = dir;

            assert!(
                current(er_dir, &hash),
                "freshly written artifacts are current"
            );
            assert!(!current(er_dir, "0000"), "a different raw is not current");

            std::fs::remove_file(path.join("diff-annotated")).unwrap();
            assert!(
                !current(er_dir, &hash),
                "missing content file is not current"
            );
            ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
            assert!(
                path.join("diff-annotated").exists(),
                "the missing file is rebuilt"
            );

            std::fs::write(path.join(".diff-annotated.sha256"), "legacy-annotated-hash").unwrap();
            assert!(
                !current(er_dir, &hash),
                "a pre-upgrade marker is not current"
            );
            ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
            assert!(
                current(er_dir, &hash),
                "rewriting restores the new marker semantics"
            );
        });
    }

    #[test]
    fn write_change_facts_rewrites_on_every_call() {
        in_bucket(|dir, er_dir| {
            let raw = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,1 +1,2 @@\n a\n+b\n";
            let kinds = FileKindRepoConfig::default();
            write_change_facts(
                er_dir,
                raw,
                RepoRules {
                    file_kinds: &kinds,
                    risk: None,
                },
            )
            .unwrap();
            let first = std::fs::read_to_string(dir.join(CHANGE_FACTS_FILE)).unwrap();
            assert!(first.contains("undeclared"));

            let risk = RiskRules {
                project: RiskRuleTable {
                    default: Some("low".to_string()),
                    ..RiskRuleTable::default()
                },
                user: RiskRuleTable::default(),
            };
            write_change_facts(
                er_dir,
                raw,
                RepoRules {
                    file_kinds: &kinds,
                    risk: Some(&risk),
                },
            )
            .unwrap();
            let second = std::fs::read_to_string(dir.join(CHANGE_FACTS_FILE)).unwrap();
            assert!(second.contains("low (default)"), "{second}");
        });
    }

    #[test]
    fn write_review_md_removes_a_stale_file() {
        in_bucket(|dir, er_dir| {
            write_review_md(er_dir, Some("x")).unwrap();
            assert!(dir.join(REVIEW_MD_FILE).exists());
            write_review_md(er_dir, None).unwrap();
            assert!(!dir.join(REVIEW_MD_FILE).exists());
            write_review_md(er_dir, None).unwrap();
        });
    }

    fn prepare_repeatedly(er_dir: &str, raw: &str) {
        for _ in 0..25 {
            ensure_review_inputs(er_dir, raw, OwnedRepoRules::default().as_rules(), Some(raw))
                .unwrap();
        }
    }

    #[test]
    fn concurrent_preparations_leave_each_file_beside_its_own_marker() {
        let temp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(temp.path()).unwrap();
        let bucket = root.join("repos/r/prs/pr-1");
        let er_dir = bucket.to_str().unwrap();
        let raws: Vec<String> = (0..2)
            .map(|i| FIXTURE_DIFF.replace("fn bar() {}", &format!("fn bar{i}() {{}}")))
            .collect();
        crate::root::with_process_test_storage_root(&root, || {
            std::thread::scope(|scope| {
                for raw in &raws {
                    scope.spawn(move || prepare_repeatedly(er_dir, raw));
                }
            });
        });
        let diff = std::fs::read_to_string(bucket.join(DIFF_TMP)).unwrap();
        let hash = compute_diff_hash(&diff);
        for marker in [DIFF_TMP_MARKER, DIFF_ANNOTATED_MARKER] {
            assert_eq!(std::fs::read_to_string(bucket.join(marker)).unwrap(), hash);
        }
        assert_eq!(
            std::fs::read_to_string(bucket.join(DIFF_ANNOTATED)).unwrap(),
            annotate_diff_raw(&diff)
        );
        assert_eq!(
            std::fs::read_to_string(bucket.join(REVIEW_MD_FILE)).unwrap(),
            diff
        );
    }

    #[test]
    fn a_bucket_outside_the_root_is_refused_before_anything_is_written() {
        let outside = tempfile::tempdir().unwrap();
        in_bucket(|_, _| {
            let er_dir = outside.path().join("bucket");
            let error = ensure_diff_artifacts(er_dir.to_str().unwrap(), FIXTURE_DIFF).unwrap_err();
            assert!(
                error.starts_with(&format!("Failed to create {}: ", er_dir.display())),
                "{error}"
            );
            assert!(!er_dir.exists());
            assert!(ensure_diff_artifacts("", FIXTURE_DIFF).is_err());
            assert_eq!(diff_tmp_hash(er_dir.to_str().unwrap()), None);
        });
    }
}
