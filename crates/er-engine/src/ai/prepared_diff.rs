//! Parent-side preparation of agent diff artifacts.
//!
//! Every agent command (review, expert, professor, triage, tour, validate,
//! scoped multi-reviewer) hands the agent a prepared diff. The parent already
//! holds the raw bytes in memory, so having each agent subprocess re-hash
//! (`sha256sum`) and re-annotate (`awk`) them repeats work the parent can do
//! once. This module centralizes that preparation:
//!
//! - [`ensure_diff_artifacts`] writes `diff-tmp` + `diff-annotated` only when
//!   the content changed (marker files) and returns the SHA-256 hash the
//!   agent must record as `diff_hash` — one hash + one annotation per changed
//!   diff instead of N subprocesses.
//! - [`annotate_diff_raw`] is the byte-identical Rust port of the agent-side
//!   `awk` script (prompts.rs `annotate_diff_command`).

pub use er_core::prepared_diff::{annotate_diff_raw, hunks_for_findings};
use std::path::Path;
use std::sync::Mutex;

/// Serializes the check+write of the diff artifacts across threads: two
/// concurrent commands on the same er_dir with different raws must not
/// interleave, or one's prompt pins hash A while diff-tmp holds writer B's
/// bytes. Held for microseconds per command — commands are seconds apart, so
/// contention is negligible.
static ARTIFACT_LOCK: Mutex<()> = Mutex::new(());

/// Directory inside a bucket where a tour keeps its own prepared diff, so it
/// never rewrites the `diff-tmp` that a review flow has pinned.
/// `ensure_diff_artifacts` creates it.
pub fn tour_input_dir(er_dir: &str) -> String {
    Path::new(er_dir)
        .join("tour-input")
        .to_string_lossy()
        .into_owned()
}

/// Write `diff-tmp` and `diff-annotated` under `er_dir` when their content
/// changed since the last command, and return the SHA-256 of `raw` — the
/// `diff_hash` the agent must record (contract: SHA-256 of `diff-tmp`).
///
/// Both markers record the **raw** hash they were derived from, not the hash
/// of the file they name. `diff-annotated` is a pure function of `raw`, so one
/// hash proves both artifacts current and the whole preparation can be skipped
/// — otherwise every call rebuilds the annotated string and hashes it, only to
/// discard both when the write turns out to be unnecessary.
///
/// Content files are written via tmp+rename (atomic): with the hash pinned
/// into the prompt, a torn read would silently mismatch the pinned hash.
pub fn ensure_diff_artifacts(er_dir: &str, raw: &str) -> Result<String, String> {
    let _guard = ARTIFACT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ensure_diff_artifacts_locked(er_dir, raw)
}

/// The body of [`ensure_diff_artifacts`]; the caller holds `ARTIFACT_LOCK`.
fn ensure_diff_artifacts_locked(er_dir: &str, raw: &str) -> Result<String, String> {
    let dir = Path::new(er_dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;
    let hash = crate::ai::compute_diff_hash(raw);

    if artifacts_current(dir, &hash) {
        return Ok(hash);
    }

    if content_changed(dir, ".diff-tmp.sha256", &hash, "diff-tmp") {
        atomic_write(dir, "diff-tmp", raw)?;
        let _ = std::fs::write(dir.join(".diff-tmp.sha256"), &hash);
    }

    #[cfg(test)]
    er_agent::agent_timing::record_annotate_pass();
    let annotated = annotate_diff_raw(raw);
    if content_changed(dir, ".diff-annotated.sha256", &hash, "diff-annotated") {
        atomic_write(dir, "diff-annotated", &annotated)?;
        let _ = std::fs::write(dir.join(".diff-annotated.sha256"), &hash);
    }
    Ok(hash)
}

/// [`ensure_diff_artifacts`], plus the `change-facts.md` triage and review read
/// to judge reach, and the `review-md.md` holding the base branch's
/// `REVIEW.md` text (removed when `review_md` is `None`, so no stale rules
/// survive). Triage and review prepare through this one, so neither sees a
/// diff without its facts.
pub fn ensure_review_inputs(
    er_dir: &str,
    raw: &str,
    rules: crate::ai::change_facts::RepoRules<'_>,
    review_md: Option<&str>,
) -> Result<String, String> {
    // One lock for both, so a concurrent command on the same bucket cannot
    // leave one diff's facts beside the other's `diff-tmp`.
    let _guard = ARTIFACT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let hash = ensure_diff_artifacts_locked(er_dir, raw)?;
    crate::ai::change_facts::write_change_facts(er_dir, raw, rules)?;
    crate::ai::review_md::write_review_md(er_dir, review_md)?;
    Ok(hash)
}

/// [`ensure_review_inputs`] for callers holding no tab (MCP, background
/// auto-triage): the rules come off the global config on disk, keyed by
/// `repo_key` from `storage::rules_key`. A caller with a tab passes the tab's
/// rules instead, so the facts agree with its header and filter.
pub fn ensure_review_inputs_from_config(
    er_dir: &str,
    raw: &str,
    repo_key: &str,
    review_md: Option<&str>,
) -> Result<String, String> {
    let config = crate::config::load_global_config();
    let rules = crate::ai::change_facts::OwnedRepoRules::from_config(
        &config,
        repo_key,
        crate::config::load_risk_rules_table(repo_key),
    );
    ensure_review_inputs(er_dir, raw, rules.as_rules(), review_md)
}

/// Whether both artifacts on disk were already derived from `hash`.
///
/// The content files must exist as well as the markers: a surviving marker
/// must never suppress a rewrite for a missing content file.
fn artifacts_current(dir: &Path, hash: &str) -> bool {
    dir.join("diff-tmp").exists()
        && dir.join("diff-annotated").exists()
        && marker_matches(dir, ".diff-tmp.sha256", hash)
        && marker_matches(dir, ".diff-annotated.sha256", hash)
}

fn marker_matches(dir: &Path, marker: &str, hash: &str) -> bool {
    std::fs::read_to_string(dir.join(marker))
        .map(|prev| prev.trim() == hash)
        .unwrap_or(false)
}

pub(crate) fn atomic_write(dir: &Path, name: &str, content: &str) -> Result<(), String> {
    let path = dir.join(name);
    er_store::atomic::write_atomic(&path, content.as_bytes())
        .map_err(|e| format!("Failed to write {name}: {e}"))
}

/// Read the recorded `diff-tmp` hash without touching the diff (used by the
/// MCP sidecar-upload path when the raw diff is not in memory).
pub fn diff_tmp_hash(er_dir: &str) -> Option<String> {
    std::fs::read_to_string(Path::new(er_dir).join(".diff-tmp.sha256"))
        .ok()
        .map(|s| s.trim().to_string())
}

/// Read the prepared diff from a bucket.
///
/// `diff-tmp` is an agent input, not a store kind; this keeps its one reader
/// here so the upload modules hold no direct filesystem call.
pub fn read_diff_tmp(er_dir: &str) -> Result<String, String> {
    let path = Path::new(er_dir).join("diff-tmp");
    std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))
}

pub fn diff_tmp_len(er_dir: &str) -> u64 {
    std::fs::metadata(Path::new(er_dir).join("diff-tmp"))
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

fn content_changed(dir: &Path, marker: &str, hash: &str, content_file: &str) -> bool {
    // Same rule as `artifacts_current`: a marker alone must not suppress a
    // rewrite for a missing content file (e.g. external cleanup).
    if !dir.join(content_file).exists() {
        return true;
    }
    match std::fs::read_to_string(dir.join(marker)) {
        Ok(prev) => prev.trim() != hash,
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE_DIFF: &str = "diff --git a/src/foo.rs b/src/foo.rs\nindex 0000000..1111111 100644\n--- a/src/foo.rs\n+++ b/src/foo.rs\n@@ -1,2 +1,3 @@\n fn foo() {}\n+fn bar() {}\n-fn baz() {}\n fn qux() {}\n";

    #[test]
    fn ensure_review_inputs_writes_and_clears_review_md() {
        let dir = tempfile::tempdir().unwrap();
        let er_dir = dir.path().to_str().unwrap();
        let rules = crate::ai::change_facts::OwnedRepoRules::default();
        ensure_review_inputs(er_dir, FIXTURE_DIFF, rules.as_rules(), Some("rules")).unwrap();
        let file = dir.path().join(crate::ai::review_md::REVIEW_MD_FILE);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "rules");
        ensure_review_inputs(er_dir, FIXTURE_DIFF, rules.as_rules(), None).unwrap();
        assert!(!file.exists());
    }

    #[test]
    fn ensure_artifacts_writes_once_then_skips_identical_content() {
        let dir = tempfile::tempdir().unwrap();
        let er_dir = dir.path().to_str().unwrap();
        let hash1 = ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
        let path = dir.path().join("diff-tmp");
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
    }

    #[test]
    fn ensure_artifacts_rewrites_when_content_changes_and_writes_annotated() {
        let dir = tempfile::tempdir().unwrap();
        let er_dir = dir.path().to_str().unwrap();
        ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
        let changed = FIXTURE_DIFF.replace("fn bar() {}", "fn bar2() {}");
        ensure_diff_artifacts(er_dir, &changed).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("diff-tmp")).unwrap(),
            changed
        );
        let annotated = std::fs::read_to_string(dir.path().join("diff-annotated")).unwrap();
        assert!(annotated.starts_with("diff --git"), "annotated written");
        assert!(
            annotated.contains("[h0 L2] +fn bar2() {}"),
            "matches changed diff"
        );
    }

    #[test]
    fn unchanged_diff_skips_the_annotation_pass() {
        let dir = tempfile::tempdir().unwrap();
        let er_dir = dir.path().to_str().unwrap();

        ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
        let after_first = er_agent::agent_timing::annotate_passes();

        ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
        ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
        assert_eq!(
            er_agent::agent_timing::annotate_passes(),
            after_first,
            "repeat calls on an unchanged diff must not rebuild the annotation"
        );

        let changed = FIXTURE_DIFF.replace("fn bar() {}", "fn bar2() {}");
        ensure_diff_artifacts(er_dir, &changed).unwrap();
        assert_eq!(
            er_agent::agent_timing::annotate_passes(),
            after_first + 1,
            "a changed diff must be re-annotated"
        );
    }

    #[test]
    fn artifacts_current_needs_both_markers_and_both_files() {
        let dir = tempfile::tempdir().unwrap();
        let er_dir = dir.path().to_str().unwrap();
        let hash = ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
        let path = Path::new(er_dir);

        assert!(
            artifacts_current(path, &hash),
            "freshly written artifacts are current"
        );
        assert!(
            !artifacts_current(path, "0000"),
            "a different raw is not current"
        );

        std::fs::remove_file(path.join("diff-annotated")).unwrap();
        assert!(
            !artifacts_current(path, &hash),
            "missing content file is not current"
        );
        ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
        assert!(
            path.join("diff-annotated").exists(),
            "the missing file is rebuilt"
        );

        // Markers written by an older build recorded the annotated hash, not
        // the raw one. Those must read as stale exactly once, not be trusted.
        std::fs::write(path.join(".diff-annotated.sha256"), "legacy-annotated-hash").unwrap();
        assert!(
            !artifacts_current(path, &hash),
            "a pre-upgrade marker is not current"
        );
        ensure_diff_artifacts(er_dir, FIXTURE_DIFF).unwrap();
        assert!(
            artifacts_current(path, &hash),
            "rewriting restores the new marker semantics"
        );
    }
}
