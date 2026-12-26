#![expect(
    clippy::unwrap_used,
    reason = "integration-test scaffolding: a failed setup step should abort the test"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use er_core::change_facts::RepoRules;
use er_core::file_kinds::FileKindRepoConfig;
use er_core::risk_rules::{RiskRule, RiskRuleTable, RiskRules};
use er_store::kinds::prepared_inputs::{
    diff_tmp_hash, diff_tmp_len, ensure_diff_artifacts, ensure_review_inputs, read_diff_tmp,
    tour_input_dir, write_review_md,
};
use er_store::Scope;

const RAW: &str = concat!(
    "diff --git a/src/router.rs b/src/router.rs\n",
    "index 1111111..2222222 100644\n",
    "--- a/src/router.rs\n",
    "+++ b/src/router.rs\n",
    "@@ -1,3 +1,4 @@\n",
    " fn route() {}\n",
    "+fn added() {}\n",
    "-fn removed() {}\n",
    " fn tail() {}\n",
    "@@ -20,2 +21,3 @@\n",
    " fn far() {}\n",
    "+fn farther() {}\n",
    "diff --git a/src/plates/service.rs b/src/plates/service.rs\n",
    "new file mode 100644\n",
    "index 0000000..3333333\n",
    "--- /dev/null\n",
    "+++ b/src/plates/service.rs\n",
    "@@ -0,0 +1,2 @@\n",
    "+pub fn serve() {}\n",
    "+pub fn stop() {}\n",
    "diff --git a/src/legacy.rs b/src/legacy.rs\n",
    "deleted file mode 100644\n",
    "index 4444444..0000000\n",
    "--- a/src/legacy.rs\n",
    "+++ /dev/null\n",
    "@@ -1,2 +0,0 @@\n",
    "-fn old() {}\n",
    "-fn older() {}\n",
    "diff --git a/tests/router_test.rs b/tests/router_test.rs\n",
    "index 5555555..6666666 100644\n",
    "--- a/tests/router_test.rs\n",
    "+++ b/tests/router_test.rs\n",
    "@@ -1 +1,2 @@\n",
    " #[test] fn t() {}\n",
    "+#[test] fn u() {}\n",
);

const REVIEW_MD: &str = "REVIEW.md files from the base branch (main). Each applies to files under its folder.\n\n## REVIEW.md\n\nKeep routes small.\n\n";

const INPUTS: [&str; 6] = [
    "diff-tmp",
    "diff-annotated",
    ".diff-tmp.sha256",
    ".diff-annotated.sha256",
    "change-facts.md",
    "review-md.md",
];

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/tests/fixtures/run_inputs/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn assert_bytes(dir: &Path, name: &str) {
    let written = std::fs::read(dir.join(name)).unwrap();
    assert!(
        written == fixture(name),
        "{name} differs from tests/fixtures/run_inputs/{name}"
    );
}

fn risk() -> RiskRules {
    RiskRules {
        project: RiskRuleTable {
            default: Some("low".to_string()),
            rules: BTreeMap::from([("src/router.rs".to_string(), RiskRule::from("high"))]),
        },
        user: RiskRuleTable::default(),
    }
}

fn with_bucket(f: impl FnOnce(&Path, &str)) {
    let temp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let bucket: PathBuf = root.join("repos/r/prs/pr-1");
    er_store::root::with_test_storage_root(&root, || {
        f(&bucket, bucket.to_str().unwrap());
    });
}

#[test]
fn review_inputs_are_written_byte_for_byte() {
    with_bucket(|bucket, er_dir| {
        let kinds = FileKindRepoConfig::default();
        let risk = risk();
        let hash =
            ensure_review_inputs(er_dir, RAW, RepoRules::new(&kinds, &risk), Some(REVIEW_MD))
                .unwrap();

        for name in INPUTS {
            assert_bytes(bucket, name);
        }
        assert_eq!(hash.as_bytes(), fixture(".diff-tmp.sha256").as_slice());
        assert_eq!(diff_tmp_hash(er_dir).as_deref(), Some(hash.as_str()));
        assert_eq!(read_diff_tmp(er_dir).unwrap(), RAW);
        assert_eq!(diff_tmp_len(er_dir), RAW.len() as u64);
    });
}

#[test]
fn a_tour_prepares_the_same_bytes_in_its_own_directory() {
    with_bucket(|bucket, er_dir| {
        let tour = tour_input_dir(er_dir);
        assert_eq!(Path::new(&tour), bucket.join("tour-input"));
        ensure_diff_artifacts(&tour, RAW).unwrap();

        for name in &INPUTS[..4] {
            assert_bytes(Path::new(&tour), name);
        }
        assert!(!bucket.join("diff-tmp").exists());
    });
}

#[test]
fn missing_inputs_read_as_absent() {
    with_bucket(|bucket, er_dir| {
        std::fs::create_dir_all(bucket).unwrap();
        assert_eq!(diff_tmp_hash(er_dir), None);
        assert_eq!(diff_tmp_len(er_dir), 0);
        let error = read_diff_tmp(er_dir).unwrap_err();
        let os = std::fs::read_to_string(bucket.join("diff-tmp")).unwrap_err();
        assert_eq!(
            error,
            format!("read {}: {os}", bucket.join("diff-tmp").display())
        );
        write_review_md(er_dir, None).unwrap();
    });
}

#[test]
fn the_arena_review_md_lands_in_its_run_directory() {
    with_bucket(|bucket, _| {
        let run = bucket.join("arena/run-1");
        write_review_md(run.to_str().unwrap(), Some(REVIEW_MD)).unwrap();
        assert_bytes(&run, "review-md.md");

        write_review_md(run.to_str().unwrap(), None).unwrap();
        assert!(!run.join("review-md.md").exists());
    });
}

#[test]
fn a_full_run_clears_exactly_its_own_previous_snapshot() {
    with_bucket(|bucket, er_dir| {
        let names = [
            "review.prev.json",
            "professor.prev.json",
            "experts/security.prev.json",
            "experts/perf.prev.json",
            "questions.prev.json",
            "notes.prev.json",
            "review-files.txt",
        ];
        for name in names {
            let path = bucket.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "{}").unwrap();
        }
        let store = er_store::layout::store();
        let scope = Scope::dir(er_dir).unwrap();

        er_store::kinds::scoped_stamp::clear_full_run_artifacts(&store, &scope, "professor")
            .unwrap();
        assert!(!bucket.join("professor.prev.json").exists());
        assert!(!bucket.join("review-files.txt").exists());
        assert!(bucket.join("review.prev.json").exists());

        er_store::kinds::scoped_stamp::clear_full_run_artifacts(&store, &scope, "expert-security")
            .unwrap();
        assert!(!bucket.join("experts/security.prev.json").exists());
        assert!(bucket.join("experts/perf.prev.json").exists());

        er_store::kinds::scoped_stamp::clear_full_run_artifacts(&store, &scope, "review").unwrap();
        assert!(!bucket.join("review.prev.json").exists());
        for kept in [
            "experts/perf.prev.json",
            "questions.prev.json",
            "notes.prev.json",
        ] {
            assert_eq!(std::fs::read(bucket.join(kept)).unwrap(), b"{}");
        }
    });
}
