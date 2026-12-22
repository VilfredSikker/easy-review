use std::path::Path;

use er_core::config::ErConfig;
use er_core::review::ErFileReview;
use er_store::sidecar_fixtures::write_sidecar_json;
use serde_json::json;

use super::*;
use crate::review_json_resource;

fn read_from_bucket(er_dir: &str, branch_diff_hash: &str) -> Option<String> {
    let overlay = er_store::kinds::arbiter::arbiter_overlay_stamp(er_dir);
    let state = er_store::kinds::loader::load_ai_state_with_arbiter(
        er_dir,
        branch_diff_hash,
        None,
        overlay.as_deref(),
    );
    let review = state.review?;
    let mut visible = review.clone();
    visible.files = review
        .files
        .iter()
        .map(|(path, file)| {
            let rows = er_core::ai_state::project_visible_findings(
                file.findings.iter().map(|finding| (path.as_str(), finding)),
                &state.arbiter_graded_keys,
            );
            let file = ErFileReview {
                risk: file.risk,
                risk_reason: file.risk_reason.clone(),
                summary: file.summary.clone(),
                findings: rows.into_iter().map(|(_, row)| row.clone()).collect(),
            };
            (path.clone(), file)
        })
        .collect();
    serde_json::to_string_pretty(&visible).ok()
}

fn write_review(er_dir: &Path, hash: &str) {
    let row = |id: &str, lens: &str| {
        json!({ "id": id, "severity": "high", "title": "same claim", "line_start": 2,
            "lens": lens, "raised_by": [lens] })
    };
    write_sidecar_json::<er_core::review::ErReview>(
        er_dir,
        json!({
            "version": 1, "diff_hash": hash, "created_at": "t0",
            "files": {
                "src/a.rs": { "risk": "medium", "findings": [
                    { "id": "a1", "severity": "medium", "title": "Old A", "line_start": 1 }
                ] },
                "src/b.rs": { "risk": "high", "findings": [
                    row("general-row", "general"), row("security-row", "security"),
                    { "id": "b1", "severity": "medium", "title": "Resolved B", "line_start": 3 }
                ] }
            }
        }),
    );
    write_sidecar_json::<er_core::scoped::ScopedReview>(
        er_dir,
        json!({
            "version": 1, "diff_hash": hash, "created_at": "t1",
            "files": { "src/a.rs": { "risk": "medium", "findings": [
                { "id": "n1", "severity": "medium", "title": "New A", "line_start": 5 }
            ] } },
            "scope_paths": ["src/a.rs"],
            "base_diff_hash": hash,
            "base_created_at": "t0",
            "host_stamped": true
        }),
    );
    let resolved = er_core::identity::finding_key("src/b.rs", Some(3), None, "Resolved B");
    write_sidecar_json::<er_core::validation::ValidationReview>(
        er_dir,
        json!({
            "version": 1, "diff_hash": hash, "review_created_at": "t0", "created_at": "t1",
            "outcomes": [{ "key": resolved, "file": "src/b.rs", "result": "resolved" }]
        }),
    );
    let claim = er_core::identity::finding_key("src/b.rs", Some(2), None, "same claim");
    write_sidecar_json::<er_core::arbiter::ArbiterReview>(
        er_dir,
        json!({
            "version": 1, "diff_hash": hash, "run_id": "run-1",
            "verdicts": [{ "id": claim, "file": "src/b.rs", "verdict": "kept",
                "confidence": "confirmed", "raised_by": ["general", "security"],
                "providers": ["provider-a"] }]
        }),
    );
}

#[test]
fn the_review_json_from_the_loaded_section_matches_the_bucket_read() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(RAW));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let loaded = content_of(&handle.view(), key)?;
        assert_eq!(review_json_resource(&loaded), Ok(None), "no review yet");
        let (er_dir, hash) = (&loaded.context.er_dir, &loaded.context.branch_diff_hash);
        write_review(Path::new(er_dir), hash);
        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
        let content = content_of(&handle.view(), key)?;

        let json = review_json_resource(&content).map_err(anyhow::Error::msg)?;
        let json = json.ok_or_else(|| anyhow::anyhow!("no review"))?;
        let old = read_from_bucket(er_dir, hash).ok_or_else(|| anyhow::anyhow!("no read"))?;
        // Parsed, since `files` is a hash map and two serialize in their own order.
        let parsed = |text: &str| serde_json::from_str::<serde_json::Value>(text);
        assert_eq!(parsed(&json)?, parsed(&old)?);
        let review: er_core::review::ErReview = serde_json::from_str(&json)?;
        let titles = |path: &str| -> Vec<String> {
            review.files[path]
                .findings
                .iter()
                .map(|finding| finding.title.clone())
                .collect()
        };
        assert_eq!(titles("src/a.rs"), ["New A"], "the scoped overlay");
        assert_eq!(
            titles("src/b.rs"),
            ["same claim", "Resolved B"],
            "the arbiter collapses the claim's two rows"
        );
        Ok(())
    })
}

#[test]
fn a_checked_finding_is_copied_with_its_new_line() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(RAW));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = content_of(&handle.view(), key)?.context.er_dir.clone();
        write_sidecar_json::<er_core::accepted_findings::AcceptedFindings>(
            Path::new(&er_dir),
            json!({ "version": 1, "findings": [{
                "file": "src/b.rs", "run_finding_id": "f1", "run_id": "r",
                "run_diff_hash": "old", "accepted_at": "t0",
                "finding": { "id": "f1", "severity": "high", "title": "Moved",
                    "line_start": 40, "line_content": "gone" }
            }] }),
        );
        write_sidecar_json::<er_core::accepted_validation::AcceptedValidation>(
            Path::new(&er_dir),
            json!({ "version": 1, "outcomes": [{
                "id": "f1", "accepted_at": "t0", "file": "src/b.rs", "diff_hash": "h",
                "checked_at": "t1", "result": "shifted",
                "anchor": { "line_start": 2, "line_content": "b-new" }
            }] }),
        );
        handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
        let content = content_of(&handle.view(), key)?;
        let json = review_json_resource(&content)
            .map_err(anyhow::Error::msg)?
            .unwrap();
        let review: er_core::review::ErReview = serde_json::from_str(&json)?;
        let row = &review.files["src/b.rs"].findings[0];
        assert_eq!(row.line_start, Some(2));
        assert_eq!(row.line_content, "b-new");
        Ok(())
    })
}

fn stage_review(staging: &Path, diff: &str) -> anyhow::Result<()> {
    std::fs::create_dir_all(staging)?;
    std::fs::write(staging.join("diff-tmp"), diff)?;
    let hash = er_core::hash::compute_diff_hash(diff);
    let files = [
        (
            "review.json",
            json!({ "version": 1, "diff_hash": hash, "created_at": "t0", "files": {} }),
        ),
        (
            "order.json",
            json!({ "version": 1, "diff_hash": hash, "order": [] }),
        ),
        (
            "checklist.json",
            json!({ "version": 1, "diff_hash": hash, "items": [] }),
        ),
    ];
    for (name, value) in files {
        std::fs::write(staging.join(name), value.to_string())?;
    }
    std::fs::write(staging.join("summary.md"), "# Summary\n")?;
    Ok(())
}

#[test]
fn a_stale_review_reports_per_file_staleness() -> anyhow::Result<()> {
    with_root(|repo| {
        let handle = actor_over(git(RAW));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = content_of(&handle.view(), key)?.context.er_dir.clone();
        let staging = tempfile::tempdir()?;
        let reviewed_diff = RAW.replace("+b-new", "+b-before");
        stage_review(staging.path(), &reviewed_diff)?;
        crate::agent_jobs::job_commit::commit_contract(
            er_agent::agent_runtime::ArtifactContract::Review,
            &staging.path().to_string_lossy(),
            &er_dir,
            None,
            &er_store::layout::store(),
        )?;

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let content = content_of(&handle.view(), key)?;
        assert!(content.ai.state.is_stale, "the review's diff moved");
        let stale: Vec<&str> = content
            .ai
            .state
            .stale_files
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(stale, ["src/b.rs"]);
        Ok(())
    })
}

fn load_view_over_branch(
    repo: &str,
    mode: DiffMode,
) -> anyhow::Result<(WorkspaceHandle, TabKey, String)> {
    let branch = RAW
        .replace("-a-old", "-a-base")
        .replace("-b-old", "-b-base");
    let git = Arc::new(
        FakeGit::default()
            .with_is_merge_in_progress(false)
            .with_current_branch(Ok("feature".to_string()))
            .with_diff_shortstat((0, 0, 0))
            .with_diff_raw(Ok(branch))
            .with_diff_raw_for_mode(mode.git_mode(), Ok(RAW.to_string())),
    );
    let handle = actor_over(git);
    let key = TabKey::next();
    handle.send_and_wait_with(
        Command::LoadTab {
            key,
            tab: working_tab(repo),
            mode: Some(mode),
        },
        WAIT,
    )?;
    let er_dir = content_of(&handle.view(), key)?.context.er_dir.clone();
    assert!(
        Path::new(&er_dir)
            .file_name()
            .and_then(|name| name.to_str())
            == Some(mode.git_mode()),
        "{er_dir} is the view's bucket"
    );
    Ok((handle, key, er_dir))
}

#[test]
fn a_staged_review_judges_files_against_the_staged_diff() -> anyhow::Result<()> {
    for mode in [DiffMode::Staged, DiffMode::Unstaged] {
        with_root(|repo| {
            let (handle, key, er_dir) = load_view_over_branch(repo, mode)?;
            let staging = tempfile::tempdir()?;
            stage_review(staging.path(), &RAW.replace("+b-new", "+b-before"))?;
            crate::agent_jobs::job_commit::commit_contract(
                er_agent::agent_runtime::ArtifactContract::Review,
                &staging.path().to_string_lossy(),
                &er_dir,
                None,
                &er_store::layout::store(),
            )?;
            handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;

            handle.send_and_wait_with(refresh(key), WAIT)?;

            let content = content_of(&handle.view(), key)?;
            let mut stale: Vec<&str> = content
                .ai
                .state
                .stale_files
                .iter()
                .map(String::as_str)
                .collect();
            stale.sort_unstable();
            assert_eq!(stale, ["src/b.rs"], "{mode:?}");
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_staged_review_of_the_shown_diff_is_fresh() -> anyhow::Result<()> {
    for mode in [DiffMode::Staged, DiffMode::Unstaged] {
        with_root(|repo| {
            let (handle, key, er_dir) = load_view_over_branch(repo, mode)?;
            let staging = tempfile::tempdir()?;
            stage_review(staging.path(), RAW)?;
            crate::agent_jobs::job_commit::commit_contract(
                er_agent::agent_runtime::ArtifactContract::Review,
                &staging.path().to_string_lossy(),
                &er_dir,
                None,
                &er_store::layout::store(),
            )?;
            write_sidecar_json::<er_core::triage::TriageReview>(
                Path::new(&er_dir),
                json!({ "version": 1, "diff_hash": er_core::hash::compute_diff_hash(RAW),
                    "verdict": { "primary": "general" } }),
            );
            handle.send_and_wait_with(Command::ReloadSidecars { key }, WAIT)?;
            let reloaded = content_of(&handle.view(), key)?;
            assert!(
                !reloaded.ai.state.is_stale,
                "{mode:?} after a sidecar reload"
            );

            handle.send_and_wait_with(refresh(key), WAIT)?;

            let content = content_of(&handle.view(), key)?;
            assert_ne!(
                content.context.branch_diff_hash, content.context.diff_hash,
                "the branch diff differs from the {mode:?} diff"
            );
            assert!(!content.ai.state.is_stale, "{mode:?} after a load");
            let ai = crate::annotations_resource(&content, &ErConfig::default()).ai;
            assert!(ai.fresh, "{mode:?}");
            assert_eq!(ai.stale_reason, None, "{mode:?}");
            assert!(ai.checklist.is_some_and(|c| c.fresh), "{mode:?} checklist");
            assert!(ai.triage.is_some_and(|t| t.fresh), "{mode:?} triage");
            Ok(())
        })?;
    }
    Ok(())
}
