use anyhow::{Context, Result};
use er_store::{Artifact, ArtifactKey, ArtifactStore, Scope, DEFAULT_LOCK_TIMEOUT};

use er_agent::agent_runtime::{ArtifactBaseline, ArtifactContract};

pub fn job_contract(task_kind: &str) -> ArtifactContract {
    match task_kind {
        "review" => ArtifactContract::Review,
        "professor" => ArtifactContract::Professor,
        "triage" => ArtifactContract::Triage,
        "tour" => ArtifactContract::Tour {
            filename: "tour.json".into(),
        },
        other => match other.strip_prefix("expert:") {
            Some(id) => ArtifactContract::Expert { id: id.to_string() },
            None => ArtifactContract::None,
        },
    }
}

pub fn tab_job_contract(command_name: &str) -> Result<ArtifactContract> {
    Ok(match command_name {
        "review" => ArtifactContract::Review,
        "professor" => ArtifactContract::Professor,
        "triage" => ArtifactContract::Triage,
        "summary" => ArtifactContract::Summary,
        "validate" => ArtifactContract::ValidateReview,
        "validate-accepted" => ArtifactContract::ValidateAccepted,
        "questions" => ArtifactContract::Questions,
        "notes" => ArtifactContract::Notes,
        "validate-comments" => ArtifactContract::ValidateComments,
        "fix-findings" => ArtifactContract::None,
        other if other.starts_with("trim-") => ArtifactContract::None,
        other => match other.strip_prefix("expert-") {
            Some(id) => ArtifactContract::Expert { id: id.to_string() },
            None => anyhow::bail!("tab job `{other}` has no artifact contract"),
        },
    })
}

pub fn update_inputs(contract: ArtifactContract) -> &'static [&'static str] {
    match contract {
        ArtifactContract::Questions => &["questions.json"],
        ArtifactContract::Notes => &["notes.json"],
        ArtifactContract::ValidateComments => &["github-comments.json", "summary.md"],
        ArtifactContract::ValidateReview => &[
            "review.json",
            "scoped/general.json",
            "validation.json",
            "summary.md",
        ],
        ArtifactContract::ValidateAccepted => &["accepted-findings.json", "review-md.md"],
        ArtifactContract::None
        | ArtifactContract::Review
        | ArtifactContract::Expert { .. }
        | ArtifactContract::Professor
        | ArtifactContract::Triage
        | ArtifactContract::Tour { .. }
        | ArtifactContract::Summary => &[],
    }
}

pub fn capture_contract(
    contract: ArtifactContract,
    staging: &str,
) -> Result<Option<ArtifactBaseline>> {
    if contract == ArtifactContract::None {
        return Ok(None);
    }
    ArtifactBaseline::capture(contract, staging)
        .map(Some)
        .with_context(|| "capture the pre-run baseline".to_string())
}

pub fn capture_baseline(
    task_kind: &str,
    scoped: bool,
    staging: &str,
) -> Result<Option<ArtifactBaseline>> {
    if scoped {
        return Ok(None);
    }
    capture_contract(job_contract(task_kind), staging)
}

#[derive(Debug, Default)]
pub struct CommitReport {
    pub written: Vec<String>,
    pub dropped: Vec<String>,
    pub evidence: std::collections::BTreeSet<String>,
}

fn finding_evidence<'a>(
    files: impl Iterator<Item = (&'a String, &'a Vec<er_core::review::Finding>)>,
) -> std::collections::BTreeSet<String> {
    files
        .flat_map(|(path, findings)| {
            findings
                .iter()
                .map(move |finding| er_core::identity::no_repeat_key(path, &finding.title))
        })
        .collect()
}

pub fn commit_staged(
    task_kind: &str,
    staging: &str,
    er_dir: &str,
    baseline: Option<&ArtifactBaseline>,
    store: &ArtifactStore,
) -> Result<CommitReport> {
    commit_contract(job_contract(task_kind), staging, er_dir, baseline, store)
        .map_err(|error| commit_error(task_kind, error))
}

pub fn commit_error(label: &str, error: anyhow::Error) -> anyhow::Error {
    anyhow::anyhow!("{label} failed to commit its output: {error:#}")
}

pub fn commit_contract(
    contract: ArtifactContract,
    staging: &str,
    er_dir: &str,
    baseline: Option<&ArtifactBaseline>,
    store: &ArtifactStore,
) -> Result<CommitReport> {
    if contract == ArtifactContract::None {
        return Ok(CommitReport::default());
    }
    if let Some(baseline) = baseline {
        baseline
            .validate(staging)
            .context("the agent wrote an invalid sidecar")?;
    }
    let staged_diff = if contract.requires_diff_hash() {
        Some(staged_diff_at(staging, contract.prepared_diff())?)
    } else {
        None
    };
    let expected_hash = staged_diff.as_deref().map(er_core::hash::compute_diff_hash);
    let scope = scope_for(er_dir)?;
    let guard = store
        .lock_scope(&scope, DEFAULT_LOCK_TIMEOUT)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    let mut written = Vec::new();
    let mut dropped = Vec::new();
    let mut evidence = std::collections::BTreeSet::new();
    match contract {
        ArtifactContract::None => {}
        ArtifactContract::Review => {
            let mut review = read_checked::<er_core::review::ErReview>(
                staging,
                "review.json",
                expected_hash.as_deref(),
                |v| v.version,
                |v| &v.diff_hash,
            )?;
            let order = read_checked::<er_core::checklist::ErOrder>(
                staging,
                "order.json",
                expected_hash.as_deref(),
                |v| v.version,
                |v| &v.diff_hash,
            )?;
            let checklist = read_checked::<er_core::checklist::ErChecklist>(
                staging,
                "checklist.json",
                expected_hash.as_deref(),
                |v| v.version,
                |v| &v.diff_hash,
            )?;
            let summary = read_non_empty(staging, "summary.md")?;
            let diff = staged_diff.as_deref().unwrap_or_default();
            er_core::hash::stamp_file_hashes(&mut review.file_hashes, diff);
            er_core::finding_context::stamp_findings(
                review.files.iter_mut().map(|(p, f)| (p, &mut f.findings)),
                diff,
            );
            evidence = finding_evidence(review.files.iter().map(|(p, f)| (p, &f.findings)));
            written.push(write_artifact(store, &guard, scope.clone(), (), &review)?);
            written.push(write_artifact(store, &guard, scope.clone(), (), &order)?);
            written.push(write_artifact(
                store,
                &guard,
                scope.clone(),
                (),
                &checklist,
            )?);
            written.push(write_summary(store, &guard, &summary)?);
        }
        ArtifactContract::Expert { id } => {
            let mut expert = read_checked::<er_core::experts::ExpertReview>(
                staging,
                &format!("experts/{id}.json"),
                expected_hash.as_deref(),
                |v| v.version,
                |v| &v.diff_hash,
            )?;
            er_core::finding_context::stamp_findings(
                expert.files.iter_mut().map(|(p, f)| (p, &mut f.findings)),
                staged_diff.as_deref().unwrap_or_default(),
            );
            evidence = finding_evidence(expert.files.iter().map(|(p, f)| (p, &f.findings)));
            let slot = er_store::ExpertId::new(&id).map_err(|error| anyhow::anyhow!("{error}"))?;
            written.push(write_artifact(store, &guard, scope.clone(), slot, &expert)?);
        }
        ArtifactContract::Professor => {
            let mut professor = read_checked::<er_core::professor::ProfessorReview>(
                staging,
                "professor.json",
                expected_hash.as_deref(),
                |v| v.version,
                |v| &v.diff_hash,
            )?;
            er_core::finding_context::stamp_findings(
                professor
                    .files
                    .iter_mut()
                    .map(|(p, f)| (p, &mut f.findings)),
                staged_diff.as_deref().unwrap_or_default(),
            );
            evidence = finding_evidence(professor.files.iter().map(|(p, f)| (p, &f.findings)));
            written.push(write_artifact(
                store,
                &guard,
                scope.clone(),
                (),
                &professor,
            )?);
        }
        ArtifactContract::Triage => {
            let triage = read_checked::<er_core::triage::TriageReview>(
                staging,
                "triage.json",
                expected_hash.as_deref(),
                |v| v.version,
                |v| &v.diff_hash,
            )?;
            written.push(write_artifact(store, &guard, scope.clone(), (), &triage)?);
        }
        ArtifactContract::Tour { filename } => {
            let tour = read_checked::<er_core::tour::ErTour>(
                staging,
                &filename,
                expected_hash.as_deref(),
                |v| v.version,
                |v| &v.diff_hash,
            )?;
            written.push(write_artifact(store, &guard, scope.clone(), (), &tour)?);
        }
        ArtifactContract::Summary => {
            let summary = read_non_empty(staging, "summary.md")?;
            written.push(write_summary(store, &guard, &summary)?);
        }
        ArtifactContract::ValidateReview => {
            let validation = read_checked::<er_core::validation::ValidationReview>(
                staging,
                "validation.json",
                expected_hash.as_deref(),
                |v| v.version,
                |v| &v.diff_hash,
            )?;
            let summary = read_non_empty(staging, "summary.md")?;
            let merged = merged_summary(staging, summary, &scope, store)?;
            written.push(write_artifact(
                store,
                &guard,
                scope.clone(),
                (),
                &validation,
            )?);
            match merged {
                Some(summary) => written.push(write_summary(store, &guard, &summary)?),
                None => dropped.push("summary.md".to_string()),
            }
        }
        ArtifactContract::ValidateAccepted => {
            let diff = staged_diff.as_deref().unwrap_or_default();
            written.extend(commit_accepted_validation(
                staging, diff, &scope, store, &guard,
            )?);
        }
        ArtifactContract::Questions => {
            let (path, lost) = commit_merged::<er_core::annotations::ErQuestions>(
                staging,
                "questions.json",
                expected_hash.as_deref(),
                scope.clone(),
                store,
                &guard,
            )?;
            written.push(path);
            dropped.extend(lost);
        }
        ArtifactContract::Notes => {
            let (path, lost) = commit_merged::<er_core::annotations::ErNotes>(
                staging,
                "notes.json",
                expected_hash.as_deref(),
                scope.clone(),
                store,
                &guard,
            )?;
            written.push(path);
            dropped.extend(lost);
        }
        ArtifactContract::ValidateComments => {
            let summary = if std::path::Path::new(staging).join("summary.md").is_file() {
                let summary = read_text(staging, "summary.md")?;
                Some(merged_summary(staging, summary, &scope, store)?)
            } else {
                None
            };
            let (path, lost) = commit_merged::<er_core::annotations::ErGithubComments>(
                staging,
                "github-comments.json",
                expected_hash.as_deref(),
                scope.clone(),
                store,
                &guard,
            )?;
            written.push(path);
            dropped.extend(lost);
            match summary {
                Some(Some(summary)) => written.push(write_summary(store, &guard, &summary)?),
                Some(None) => dropped.push("summary.md".to_string()),
                None => {}
            }
        }
    }
    Ok(CommitReport {
        written,
        dropped,
        evidence,
    })
}

// ADR 0142
fn commit_accepted_validation(
    staging: &str,
    diff: &str,
    scope: &Scope,
    store: &ArtifactStore,
    guard: &er_store::ScopeGuard,
) -> Result<Vec<String>> {
    use er_core::accepted_findings::AcceptedFindings;
    use er_core::accepted_validation::{
        merge_draft, with_tally, AcceptedValidation, AcceptedValidationDraft, AskedRow, ASKED_FILE,
    };
    let name = AcceptedValidation::FILE;
    let mut draft: AcceptedValidationDraft = read_json(staging, name)?;
    super::sidecar_upload::check_version(name, draft.version, AcceptedValidation::VERSION)?;
    let diff_hash = er_core::hash::compute_diff_hash(diff);
    super::sidecar_upload::check_diff_hash(name, &draft.diff_hash, &diff_hash)?;
    let asked: Vec<AskedRow> = read_json(staging, ASKED_FILE)?;
    let unanswered = draft.only_asked(&asked);
    let accepted =
        stored_or_none::<AcceptedFindings>(store, scope)?.unwrap_or_else(AcceptedFindings::empty);
    let held = stored_or_none::<AcceptedValidation>(store, scope)?.unwrap_or_default();
    let now = er_core::clock::now_rfc3339();
    let (merged, mut tally) = merge_draft(held.outcomes, draft, &accepted, diff, &now);
    tally.unanswered = unanswered;
    if tally.answered() == 0 {
        anyhow::bail!("the agent answered none of the accepted findings in {name}");
    }
    let mut written = vec![write_artifact(store, guard, scope.clone(), (), &merged)?];
    match stored_summary(store, scope)? {
        er_store::Loaded::Unreadable(reason) => {
            log::warn!("summary.md is unreadable ({reason:?}); the re-check is not noted in it");
        }
        held => {
            let text = match held {
                er_store::Loaded::Found(stored) => stored.value,
                _ => String::new(),
            };
            written.push(write_summary(
                store,
                guard,
                &with_tally(&text, &tally.line()),
            )?);
        }
    }
    Ok(written)
}

fn stored_summary(store: &ArtifactStore, scope: &Scope) -> Result<er_store::Loaded<String>> {
    let path = er_store::RelPath::new("summary.md").map_err(|error| anyhow::anyhow!("{error}"))?;
    store
        .read_text(scope, &path)
        .map_err(|error| anyhow::anyhow!("{error}"))
}

fn stored_or_none<T: Artifact<Slot = ()>>(
    store: &ArtifactStore,
    scope: &Scope,
) -> Result<Option<T>> {
    let key =
        ArtifactKey::<T>::new(scope.clone(), ()).map_err(|error| anyhow::anyhow!("{error}"))?;
    match store
        .read(&key)
        .map_err(|error| anyhow::anyhow!("{error}"))?
    {
        er_store::Loaded::Found(stored) => Ok(Some(stored.value)),
        er_store::Loaded::Absent => Ok(None),
        er_store::Loaded::Unreadable(reason) => anyhow::bail!(
            "the stored {} is unreadable ({reason:?}); refusing to replace it",
            T::FILE
        ),
    }
}

fn commit_merged<T: er_core::job_merge::MergeById<Slot = ()>>(
    staging: &str,
    name: &str,
    expected_hash: Option<&str>,
    scope: Scope,
    store: &ArtifactStore,
    guard: &er_store::ScopeGuard,
) -> Result<(String, Vec<String>)> {
    let theirs = read_checked::<T>(
        staging,
        name,
        expected_hash,
        |v| v.schema_version(),
        |v| v.diff_hash().unwrap_or_default(),
    )?;
    let base = read_optional::<T>(&base_path(staging, name))?;
    let key =
        ArtifactKey::<T>::new(scope.clone(), ()).map_err(|error| anyhow::anyhow!("{error}"))?;
    let current = stored_or_none::<T>(store, &scope)?;
    let (merged, dropped) =
        er_core::job_merge::merge_by_id(base.as_ref(), &theirs, current.as_ref());
    store
        .write_locked(guard, &key, &merged)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    Ok((store.path(&key).to_string_lossy().into_owned(), dropped))
}

// ADR 0112
fn merged_summary(
    staging: &str,
    staged: String,
    scope: &Scope,
    store: &ArtifactStore,
) -> Result<Option<String>> {
    use er_core::accepted_validation::{tally_in, with_tally, without_tally};
    let base = base_path(staging, "summary.md");
    let base = if base.is_file() {
        let text = std::fs::read_to_string(&base)
            .with_context(|| format!("read the launch copy {}", base.display()))?;
        Some(text)
    } else {
        None
    };
    let current = match (stored_summary(store, scope)?, &base) {
        (er_store::Loaded::Found(stored), _) => stored.value,
        (er_store::Loaded::Absent, _) | (er_store::Loaded::Unreadable(_), None) => {
            return Ok(Some(staged));
        }
        (er_store::Loaded::Unreadable(reason), Some(_)) => anyhow::bail!(
            "the stored summary.md is unreadable ({reason:?}); refusing to replace it"
        ),
    };
    let merged = match &base {
        None => Some(staged),
        Some(base) => merged_body(
            &without_tally(base),
            without_tally(&staged),
            &without_tally(&current),
        ),
    };
    Ok(merged.map(|body| match tally_in(&current) {
        Some(tally) => with_tally(&body, tally),
        None => body,
    }))
}

fn merged_body(base: &str, staged: String, current: &str) -> Option<String> {
    let base = base.trim_end();
    if current.trim_end() == base {
        return Some(staged);
    }
    if base.is_empty() {
        return Some(format!("{}\n{staged}", current.trim_end()));
    }
    staged
        .strip_prefix(base)
        .filter(|added| added.is_empty() || added.starts_with(['\r', '\n']))
        .map(|added| format!("{}{added}", current.trim_end()))
}

fn base_path(staging: &str, name: &str) -> std::path::PathBuf {
    std::path::Path::new(staging).join(".base").join(name)
}

fn read_optional<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Result<Option<T>> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(None);
    };
    serde_json::from_str(&text)
        .with_context(|| format!("parse the launch copy {}", path.display()))
        .map(Some)
}

pub fn commit_staged_scoped(
    command_name: &str,
    staging: &str,
    er_dir: &str,
    store: &ArtifactStore,
) -> Result<Vec<String>> {
    let Some(overlay) = er_store::kinds::scoped_stamp::scoped_overlay_path(command_name) else {
        return Ok(Vec::new());
    };
    commit_staged_overlay(command_name, &overlay, staging, er_dir, store)
        .map_err(|error| commit_error(&format!("{command_name} scoped overlay"), error))
}

fn commit_staged_overlay(
    command_name: &str,
    overlay: &str,
    staging: &str,
    er_dir: &str,
    store: &ArtifactStore,
) -> Result<Vec<String>> {
    let text = read_text(staging, overlay)?;
    let version = serde_json::from_str::<serde_json::Value>(&text)
        .context("invalid scoped overlay JSON")?
        .get("version")
        .and_then(serde_json::Value::as_u64);
    if version != Some(1) {
        anyhow::bail!("scoped overlay has version {version:?}; this build accepts 1");
    }
    let diff = staged_diff(staging)?;
    let diff_hash = er_core::hash::compute_diff_hash(&diff);
    let scope = scope_for(er_dir)?;
    let guard = store
        .lock_scope(&scope, DEFAULT_LOCK_TIMEOUT)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    let written = match command_name {
        "review" => {
            let mut value: er_core::scoped::ScopedReview =
                serde_json::from_str(&text).context("invalid scoped review overlay")?;
            check_scoped_hash(&value, &diff_hash, "review")?;
            er_core::hash::stamp_file_hashes(&mut value.file_hashes, &diff);
            er_core::finding_context::stamp_findings(
                value.files.iter_mut().map(|(p, f)| (p, &mut f.findings)),
                &diff,
            );
            write_artifact(store, &guard, scope, (), &value)?
        }
        "professor" => {
            let mut value: er_core::scoped::ScopedProfessorReview =
                serde_json::from_str(&text).context("invalid scoped professor overlay")?;
            check_scoped_hash(&value, &diff_hash, "professor")?;
            er_core::finding_context::stamp_findings(
                value.files.iter_mut().map(|(p, f)| (p, &mut f.findings)),
                &diff,
            );
            write_artifact(store, &guard, scope, (), &value)?
        }
        _ => {
            let id = command_name
                .strip_prefix("expert-")
                .context("scoped overlay for an unknown command")?;
            let mut value: er_core::scoped::ScopedExpertReview =
                serde_json::from_str(&text).context("invalid scoped expert overlay")?;
            check_scoped_hash(&value, &diff_hash, "expert")?;
            er_core::finding_context::stamp_findings(
                value.files.iter_mut().map(|(p, f)| (p, &mut f.findings)),
                &diff,
            );
            let slot = er_store::ExpertId::new(id).map_err(|error| anyhow::anyhow!("{error}"))?;
            write_artifact(store, &guard, scope, slot, &value)?
        }
    };
    Ok(vec![written])
}

pub fn commit_diagram(
    diagram: &er_core::diagram::ErDiagram,
    id: &str,
    er_dir: &str,
    store: &ArtifactStore,
) -> Result<String> {
    let scope = scope_for(er_dir)?;
    let guard = store
        .lock_scope(&scope, DEFAULT_LOCK_TIMEOUT)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    let slot = er_store::DiagramId::new(id).map_err(|error| anyhow::anyhow!("{error}"))?;
    write_artifact(store, &guard, scope, slot, diagram)
}

fn scope_for(er_dir: &str) -> Result<Scope> {
    Scope::dir(er_dir).map_err(|error| anyhow::anyhow!("{error}"))
}

fn staged_diff(staging: &str) -> Result<String> {
    staged_diff_at(staging, "diff-tmp")
}

pub fn scoped_evidence(command_name: &str, staging: &str) -> std::collections::BTreeSet<String> {
    let Some(overlay) = er_store::kinds::scoped_stamp::scoped_overlay_path(command_name) else {
        return std::collections::BTreeSet::new();
    };
    let value = read_text(staging, &overlay)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    let Some(files) = value
        .as_ref()
        .and_then(|value| value.get("files"))
        .and_then(serde_json::Value::as_object)
    else {
        return std::collections::BTreeSet::new();
    };
    files
        .iter()
        .flat_map(|(path, file)| {
            file.get("findings")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|finding| finding.get("title").and_then(serde_json::Value::as_str))
                .map(move |title| er_core::identity::no_repeat_key(path, title))
        })
        .collect()
}

pub fn staged_proposals(staging: &str) -> Option<Result<String, String>> {
    use std::io::Read;
    let file = er_core::proposals::PROPOSALS_FILE;
    let path = std::path::Path::new(staging).join(file);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() {
        return Some(Err(format!("{file} is not a plain file")));
    }
    let limit = u64::try_from(er_core::proposals::MAX_FILE_BYTES).unwrap_or(u64::MAX) + 1;
    let mut raw = String::new();
    Some(
        std::fs::File::open(&path)
            .and_then(|opened| opened.take(limit).read_to_string(&mut raw))
            .map(|_| raw)
            .map_err(|error| format!("{file} could not be read: {error}")),
    )
}

fn staged_diff_at(staging: &str, name: &str) -> Result<String> {
    let path = std::path::Path::new(staging).join(name);
    std::fs::read_to_string(&path).with_context(|| format!("read staged diff {}", path.display()))
}

fn check_scoped_hash<T: Artifact>(value: &T, diff_hash: &str, label: &str) -> Result<()> {
    let found = value
        .diff_hash()
        .with_context(|| format!("scoped {label} overlay has no diff_hash"))?;
    super::sidecar_upload::check_diff_hash(&format!("scoped {label} overlay"), found, diff_hash)
}

fn read_text(dir: &str, name: &str) -> Result<String> {
    let path = std::path::Path::new(dir).join(name);
    std::fs::read_to_string(&path).with_context(|| format!("read staged output {}", path.display()))
}

fn read_json<T: serde::de::DeserializeOwned>(dir: &str, name: &str) -> Result<T> {
    let text = read_text(dir, name)?;
    serde_json::from_str(&text).with_context(|| format!("parse staged output {name}"))
}

fn read_checked<T: Artifact>(
    dir: &str,
    name: &str,
    expected_hash: Option<&str>,
    version: impl FnOnce(&T) -> u32,
    hash: impl FnOnce(&T) -> &str,
) -> Result<T> {
    let value: T = read_json(dir, name)?;
    super::sidecar_upload::check_version(name, version(&value), T::VERSION)?;
    let expected = expected_hash.with_context(|| format!("{name} has no diff hash to check"))?;
    super::sidecar_upload::check_diff_hash(name, hash(&value), expected)?;
    Ok(value)
}

fn read_non_empty(dir: &str, name: &str) -> Result<String> {
    let text = read_text(dir, name)?;
    if text.trim().is_empty() {
        anyhow::bail!("agent wrote an empty {name}");
    }
    Ok(text)
}

fn write_artifact<T: Artifact>(
    store: &ArtifactStore,
    guard: &er_store::ScopeGuard,
    scope: Scope,
    slot: T::Slot,
    value: &T,
) -> Result<String> {
    let key = ArtifactKey::<T>::new(scope, slot).map_err(|error| anyhow::anyhow!("{error}"))?;
    store
        .write_locked(guard, &key, value)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    Ok(store.path(&key).to_string_lossy().into_owned())
}

fn write_summary(
    store: &ArtifactStore,
    guard: &er_store::ScopeGuard,
    summary: &str,
) -> Result<String> {
    let path = er_store::RelPath::new("summary.md").map_err(|error| anyhow::anyhow!("{error}"))?;
    store
        .write_text_locked(guard, &path, summary)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    Ok(guard
        .scope_dir()
        .join(path.as_path())
        .to_string_lossy()
        .into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO_FILE_DIFF: &str =
        "diff --git a/src/a.rs b/src/a.rs\n+a\ndiff --git a/src/b.rs b/src/b.rs\n+b\n";

    fn stored<T: Artifact<Slot = ()>>(bucket: &std::path::Path) -> T {
        let key = ArtifactKey::<T>::new(Scope::dir(bucket.to_str().unwrap()).unwrap(), ()).unwrap();
        match er_store::layout::store().read(&key).unwrap() {
            er_store::Loaded::Found(stored) => stored.value,
            _ => panic!("expected a stored artifact"),
        }
    }

    #[test]
    fn review_commit_stamps_file_hashes_from_the_staged_diff() {
        let tmp = tempfile::tempdir().unwrap();
        let bucket = tmp.path().join("bucket");
        let staging = tmp.path().join("staging");
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("diff-tmp"), TWO_FILE_DIFF).unwrap();
        let hash = er_core::hash::compute_diff_hash(TWO_FILE_DIFF);
        let write = |name: &str, value: serde_json::Value| {
            std::fs::write(staging.join(name), value.to_string()).unwrap();
        };
        write(
            "review.json",
            serde_json::json!({
                "version": 1,
                "diff_hash": hash,
                "file_hashes": { "src/a.rs": "agent guess" },
                "files": {},
            }),
        );
        write(
            "order.json",
            serde_json::json!({ "version": 1, "diff_hash": hash, "order": [] }),
        );
        write(
            "checklist.json",
            serde_json::json!({ "version": 1, "diff_hash": hash, "items": [] }),
        );
        std::fs::write(staging.join("summary.md"), "# Summary\n").unwrap();

        er_store::root::with_test_storage_root(tmp.path(), || {
            commit_contract(
                ArtifactContract::Review,
                &staging.to_string_lossy(),
                &bucket.to_string_lossy(),
                None,
                &er_store::layout::store(),
            )
            .unwrap();
            let review: er_core::review::ErReview = stored(&bucket);
            assert_eq!(
                review.file_hashes,
                er_core::hash::compute_per_file_hashes(TWO_FILE_DIFF)
            );
        });
    }

    fn commit_a_tour_staged_from(bucket: &std::path::Path) -> Result<CommitReport> {
        let bucket_dir = bucket.to_string_lossy().into_owned();
        let tour_dir = er_store::kinds::prepared_inputs::tour_input_dir(&bucket_dir);
        let hash =
            er_store::kinds::prepared_inputs::ensure_diff_artifacts(&tour_dir, TWO_FILE_DIFF)
                .unwrap();
        let staging = super::super::job_staging::create().unwrap();
        staging.stage_inputs(&bucket_dir).unwrap();
        let baseline = capture_baseline("tour", false, &staging.path()).unwrap();
        std::fs::write(
            std::path::Path::new(&staging.path()).join("tour.json"),
            serde_json::json!({
                "version": 1,
                "diff_hash": hash,
                "title": "Tour: two files",
                "pillars": [],
            })
            .to_string(),
        )
        .unwrap();
        commit_staged(
            "tour",
            &staging.path(),
            &bucket_dir,
            baseline.as_ref(),
            &er_store::layout::store(),
        )
    }

    #[test]
    fn a_pr_tour_commits_against_the_diff_it_prepared_in_tour_input() {
        let tmp = tempfile::tempdir().unwrap();
        let bucket = tmp.path().join("pr-bucket");
        std::fs::create_dir_all(&bucket).unwrap();

        er_store::root::with_test_storage_root(tmp.path(), || {
            let report = commit_a_tour_staged_from(&bucket).unwrap();
            assert_eq!(report.written.len(), 1, "{report:?}");
            let tour: er_core::tour::ErTour = stored(&bucket);
            assert_eq!(tour.title, "Tour: two files");
        });
    }

    #[test]
    fn a_tour_ignores_a_review_diff_left_in_the_bucket() {
        let tmp = tempfile::tempdir().unwrap();
        let bucket = tmp.path().join("branch-bucket");
        std::fs::create_dir_all(&bucket).unwrap();

        er_store::root::with_test_storage_root(tmp.path(), || {
            er_store::kinds::prepared_inputs::ensure_diff_artifacts(
                &bucket.to_string_lossy(),
                "diff --git a/old.rs b/old.rs\n+old\n",
            )
            .unwrap();
            commit_a_tour_staged_from(&bucket).unwrap();
            let tour: er_core::tour::ErTour = stored(&bucket);
            assert_eq!(tour.title, "Tour: two files");
        });
    }

    #[test]
    fn scoped_review_commit_stamps_its_scope_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let bucket = tmp.path().join("bucket");
        let staging = tmp.path().join("staging");
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::create_dir_all(staging.join("scoped")).unwrap();
        let full = format!("{TWO_FILE_DIFF}diff --git a/src/c.rs b/src/c.rs\n+c\n");
        let scope_paths = vec!["src/a.rs".to_string(), "src/c.rs".to_string()];
        let filtered = er_core::diff::filter_raw_diff_by_paths(&full, &scope_paths);
        std::fs::write(staging.join("diff-tmp"), &filtered).unwrap();
        std::fs::write(
            staging.join("scoped/general.json"),
            serde_json::json!({
                "version": 1,
                "diff_hash": er_core::hash::compute_diff_hash(&filtered),
                "file_hashes": { "src/a.rs": "agent guess", "src/b.rs": "agent guess" },
                "files": {},
            })
            .to_string(),
        )
        .unwrap();

        er_store::root::with_test_storage_root(tmp.path(), || {
            commit_staged_scoped(
                "review",
                &staging.to_string_lossy(),
                &bucket.to_string_lossy(),
                &er_store::layout::store(),
            )
            .unwrap();
            let overlay: er_core::scoped::ScopedReview = stored(&bucket);
            let full_hashes = er_core::hash::compute_per_file_hashes(&full);
            let mut expected = std::collections::HashMap::new();
            for path in &scope_paths {
                expected.insert(path.clone(), full_hashes[path].clone());
            }
            assert_eq!(overlay.file_hashes, expected);
        });
    }

    const HUNK_DIFF: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,6 +1,7 @@
 fn one() {
 let a = 1;
 let b = 2;
+    return None;
 let c = 3;
 let d = 4;
 }
";

    fn unstamped_files() -> serde_json::Value {
        serde_json::json!({ "src/a.rs": { "risk": "medium", "findings": [{
            "id": "f1", "severity": "medium", "title": "claim",
            "hunk_index": 0, "line_start": 4
        }] } })
    }

    fn assert_stamped(findings: &[er_core::review::Finding]) {
        let finding = &findings[0];
        assert_eq!(finding.line_content, "    return None;");
        assert_eq!(
            finding.context_before,
            ["fn one() {", "let a = 1;", "let b = 2;"]
        );
        assert_eq!(finding.context_after, ["let c = 3;", "let d = 4;", "}"]);
    }

    fn staged_with(
        name: &str,
        value: serde_json::Value,
    ) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let bucket = tmp.path().join("bucket");
        let staging = tmp.path().join("staging");
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::create_dir_all(staging.join("experts")).unwrap();
        std::fs::create_dir_all(staging.join("scoped")).unwrap();
        std::fs::write(staging.join("diff-tmp"), HUNK_DIFF).unwrap();
        std::fs::write(staging.join(name), value.to_string()).unwrap();
        (tmp, bucket, staging)
    }

    fn commit(contract: ArtifactContract, staging: &std::path::Path, bucket: &std::path::Path) {
        commit_contract(
            contract,
            &staging.to_string_lossy(),
            &bucket.to_string_lossy(),
            None,
            &er_store::layout::store(),
        )
        .unwrap();
    }

    #[test]
    fn review_commit_stamps_finding_context_from_the_staged_diff() {
        let hash = er_core::hash::compute_diff_hash(HUNK_DIFF);
        let (tmp, bucket, staging) = staged_with(
            "review.json",
            serde_json::json!({ "version": 1, "diff_hash": hash, "files": unstamped_files() }),
        );
        let write = |name: &str, value: serde_json::Value| {
            std::fs::write(staging.join(name), value.to_string()).unwrap();
        };
        write(
            "order.json",
            serde_json::json!({ "version": 1, "diff_hash": hash, "order": [] }),
        );
        write(
            "checklist.json",
            serde_json::json!({ "version": 1, "diff_hash": hash, "items": [] }),
        );
        std::fs::write(staging.join("summary.md"), "# Summary\n").unwrap();

        er_store::root::with_test_storage_root(tmp.path(), || {
            commit(ArtifactContract::Review, &staging, &bucket);
            let review: er_core::review::ErReview = stored(&bucket);
            assert_stamped(&review.files["src/a.rs"].findings);
        });
    }

    #[test]
    fn expert_and_professor_commits_stamp_finding_context() {
        let hash = er_core::hash::compute_diff_hash(HUNK_DIFF);
        let (tmp, bucket, staging) = staged_with(
            "experts/security.json",
            serde_json::json!({ "version": 1, "expert_id": "security", "diff_hash": hash,
                "files": unstamped_files() }),
        );
        std::fs::write(
            staging.join("professor.json"),
            serde_json::json!({ "version": 1, "diff_hash": hash, "files": unstamped_files() })
                .to_string(),
        )
        .unwrap();

        er_store::root::with_test_storage_root(tmp.path(), || {
            commit(
                ArtifactContract::Expert {
                    id: "security".to_string(),
                },
                &staging,
                &bucket,
            );
            commit(ArtifactContract::Professor, &staging, &bucket);
            let key = ArtifactKey::<er_core::experts::ExpertReview>::new(
                Scope::dir(bucket.to_str().unwrap()).unwrap(),
                er_store::ExpertId::new("security").unwrap(),
            )
            .unwrap();
            let er_store::Loaded::Found(expert) = er_store::layout::store().read(&key).unwrap()
            else {
                panic!("expected the expert review");
            };
            assert_stamped(&expert.value.files["src/a.rs"].findings);
            let professor: er_core::professor::ProfessorReview = stored(&bucket);
            assert_stamped(&professor.files["src/a.rs"].findings);
        });
    }

    #[test]
    fn scoped_review_commit_stamps_finding_context() {
        let (tmp, bucket, staging) = staged_with(
            "scoped/general.json",
            serde_json::json!({
                "version": 1,
                "diff_hash": er_core::hash::compute_diff_hash(HUNK_DIFF),
                "files": unstamped_files(),
            }),
        );

        er_store::root::with_test_storage_root(tmp.path(), || {
            commit_staged_scoped(
                "review",
                &staging.to_string_lossy(),
                &bucket.to_string_lossy(),
                &er_store::layout::store(),
            )
            .unwrap();
            let overlay: er_core::scoped::ScopedReview = stored(&bucket);
            assert_stamped(&overlay.files["src/a.rs"].findings);
        });
    }

    const STORED_SUMMARY: &str = "The review summary.\n";

    fn with_summary_bucket(test: impl FnOnce(&std::path::Path)) {
        let tmp = tempfile::tempdir().unwrap();
        let bucket = tmp.path().join("bucket");
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::write(bucket.join("diff-tmp"), HUNK_DIFF).unwrap();
        std::fs::write(bucket.join("summary.md"), STORED_SUMMARY).unwrap();
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::annotations::ErGithubComments>(
            &bucket,
            serde_json::json!({ "version": 1, "diff_hash": "older", "comments": [] }),
        );
        er_store::root::with_test_storage_root(tmp.path(), || test(&bucket));
    }

    struct Validation {
        contract: ArtifactContract,
        staging: super::super::job_staging::JobStaging,
        baseline: Option<ArtifactBaseline>,
    }

    impl Validation {
        fn launch(contract: ArtifactContract, bucket: &std::path::Path) -> Self {
            let bucket = bucket.to_str().unwrap();
            let staging = super::super::job_staging::create().unwrap();
            staging.stage_inputs(bucket).unwrap();
            staging
                .stage_update_inputs(bucket, update_inputs(contract.clone()))
                .unwrap();
            let baseline = capture_contract(contract.clone(), &staging.path()).unwrap();
            Self {
                contract,
                staging,
                baseline,
            }
        }

        fn answer(&self, summary: &str) {
            let hash = er_core::hash::compute_diff_hash(HUNK_DIFF);
            let (name, value) = if self.contract == ArtifactContract::ValidateReview {
                (
                    "validation.json",
                    serde_json::json!({ "version": 1, "diff_hash": hash,
                        "review_created_at": "t0", "created_at": "t1", "outcomes": [] }),
                )
            } else {
                (
                    "github-comments.json",
                    serde_json::json!({ "version": 1, "diff_hash": hash, "comments": [] }),
                )
            };
            let staging = std::path::PathBuf::from(self.staging.path());
            std::fs::write(staging.join(name), value.to_string()).unwrap();
            std::fs::write(staging.join("summary.md"), summary).unwrap();
        }

        fn commit(&self, bucket: &std::path::Path) -> CommitReport {
            commit_contract(
                self.contract.clone(),
                &self.staging.path(),
                bucket.to_str().unwrap(),
                self.baseline.as_ref(),
                &er_store::layout::store(),
            )
            .unwrap()
        }
    }

    #[test]
    fn two_validations_from_one_summary_both_keep_their_line() {
        for comments_first in [false, true] {
            with_summary_bucket(|bucket| {
                let review = Validation::launch(ArtifactContract::ValidateReview, bucket);
                let comments = Validation::launch(ArtifactContract::ValidateComments, bucket);
                review.answer(&format!("{STORED_SUMMARY}\nRefresh: 1 removed.\n"));
                comments.answer(&format!("{STORED_SUMMARY}Comment refresh: 2 resolved.\n"));
                let (first, second, expected) = if comments_first {
                    (
                        &comments,
                        &review,
                        "The review summary.\nComment refresh: 2 resolved.\n\nRefresh: 1 removed.\n",
                    )
                } else {
                    (
                        &review,
                        &comments,
                        "The review summary.\n\nRefresh: 1 removed.\nComment refresh: 2 resolved.\n",
                    )
                };
                first.commit(bucket);
                second.commit(bucket);
                assert_eq!(
                    std::fs::read_to_string(bucket.join("summary.md")).unwrap(),
                    expected
                );
            });
        }
    }

    #[test]
    fn a_validation_that_rewrote_the_summary_does_not_replace_a_newer_one() {
        for contract in [
            ArtifactContract::ValidateReview,
            ArtifactContract::ValidateComments,
        ] {
            for rewrite in ["Rewritten.\n", "The review summary.x\n"] {
                with_summary_bucket(|bucket| {
                    let validation = Validation::launch(contract.clone(), bucket);
                    validation.answer(rewrite);
                    std::fs::write(bucket.join("summary.md"), "A newer summary.\n").unwrap();
                    let report = validation.commit(bucket);
                    assert_eq!(
                        std::fs::read_to_string(bucket.join("summary.md")).unwrap(),
                        "A newer summary.\n"
                    );
                    assert_eq!(report.dropped, ["summary.md"]);
                });
            }
        }
    }

    #[test]
    fn validate_comments_replaces_the_summary_whole_because_it_is_regenerated_output() {
        let tmp = tempfile::tempdir().unwrap();
        let bucket = tmp.path().join("bucket");
        let staging = tmp.path().join("staging");
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        let diff = "diff --git a/a.rs b/a.rs\n";
        std::fs::write(staging.join("diff-tmp"), diff).unwrap();
        std::fs::write(
            staging.join("github-comments.json"),
            serde_json::json!({
                "version": 1,
                "diff_hash": er_core::hash::compute_diff_hash(diff),
                "comments": [],
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(staging.join("summary.md"), "regenerated\n").unwrap();
        std::fs::write(
            bucket.join("summary.md"),
            "stored summary\nwith its own lines\n",
        )
        .unwrap();

        er_store::root::with_test_storage_root(tmp.path(), || {
            commit_contract(
                ArtifactContract::ValidateComments,
                &staging.to_string_lossy(),
                &bucket.to_string_lossy(),
                None,
                &er_store::layout::store(),
            )
            .unwrap();
        });

        assert_eq!(
            std::fs::read_to_string(bucket.join("summary.md")).unwrap(),
            "regenerated\n"
        );
    }

    fn accepted_bucket(root: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
        let (bucket, staging) = (root.join("bucket"), root.join("staging"));
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        er_store::sidecar_fixtures::write_sidecar_json::<
            er_core::accepted_findings::AcceptedFindings,
        >(
            &bucket,
            serde_json::json!({"version": 1, "findings": [{
                "file": "src/a.rs", "run_finding_id": "f1", "run_id": "r",
                "run_diff_hash": "old", "accepted_at": "t0",
                "finding": {"id": "arena-r-f1", "severity": "high", "title": "deep", "line_start": 9}
            }]}),
        );
        std::fs::write(staging.join("diff-tmp"), PLACED_DIFF).unwrap();
        std::fs::write(
            staging.join("accepted-to-check.json"),
            r#"[{"id": "arena-r-f1", "accepted_at": "t0"}]"#,
        )
        .unwrap();
        (bucket, staging)
    }

    const PLACED_DIFF: &str =
        "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,1 +1,2 @@\n fn one() {\n+let placed = 1;\n";

    fn write_recheck(staging: &std::path::Path, hash: &str) {
        std::fs::write(
            staging.join("accepted-validation.json"),
            serde_json::json!({"version": 1, "diff_hash": hash, "outcomes": [
                {"id": "arena-r-f1", "accepted_at": "t0", "result": "shifted", "line_start": 2}
            ]})
            .to_string(),
        )
        .unwrap();
    }

    fn commit_recheck(staging: &std::path::Path, bucket: &std::path::Path) -> Result<CommitReport> {
        commit_contract(
            ArtifactContract::ValidateAccepted,
            &staging.to_string_lossy(),
            &bucket.to_string_lossy(),
            None,
            &er_store::layout::store(),
        )
    }

    #[test]
    fn a_recheck_of_accepted_findings_is_stored_beside_them() {
        let tmp = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let (bucket, staging) = accepted_bucket(tmp.path());
            std::fs::write(bucket.join("summary.md"), "# Summary\n").unwrap();
            let accepted = std::fs::read(bucket.join("accepted-findings.json")).unwrap();
            write_recheck(&staging, &er_core::hash::compute_diff_hash(PLACED_DIFF));

            commit_recheck(&staging, &bucket).unwrap();

            let held: er_core::accepted_validation::AcceptedValidation = stored(&bucket);
            let anchor = held.outcomes[0].anchor.as_ref().unwrap();
            assert_eq!(anchor.line_content, "let placed = 1;");
            assert_eq!(
                std::fs::read(bucket.join("accepted-findings.json")).unwrap(),
                accepted
            );
            let summary = std::fs::read_to_string(bucket.join("summary.md")).unwrap();
            assert!(summary.starts_with("# Summary\n\n"), "{summary}");
            assert!(summary.contains("1 re-anchored"), "{summary}");
        });
    }

    #[test]
    fn a_recheck_changes_only_the_findings_it_was_asked_about() {
        let tmp = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let (bucket, staging) = accepted_bucket(tmp.path());
            write_recheck(&staging, &er_core::hash::compute_diff_hash(PLACED_DIFF));
            std::fs::write(
                staging.join("accepted-to-check.json"),
                r#"[{"id": "another", "accepted_at": "t0"}]"#,
            )
            .unwrap();
            assert!(commit_recheck(&staging, &bucket).is_err());
            assert!(!bucket.join("accepted-validation.json").exists());

            std::fs::write(
                staging.join("accepted-to-check.json"),
                r#"[{"id": "arena-r-f1", "accepted_at": "t0"}, {"id": "another", "accepted_at": "t0"}]"#,
            )
            .unwrap();
            commit_recheck(&staging, &bucket).unwrap();
            let summary = std::fs::read_to_string(bucket.join("summary.md")).unwrap();
            assert!(summary.contains("1 not answered"), "{summary}");
        });
    }

    #[test]
    fn a_recheck_that_answers_no_finding_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let (bucket, staging) = accepted_bucket(tmp.path());
            let hash = er_core::hash::compute_diff_hash(PLACED_DIFF);
            std::fs::write(
                staging.join("accepted-validation.json"),
                serde_json::json!({"version": 1, "diff_hash": hash, "outcomes": [
                    {"id": "unknown", "accepted_at": "t0", "result": "persists"}
                ]})
                .to_string(),
            )
            .unwrap();
            assert!(commit_recheck(&staging, &bucket).is_err());
            assert!(!bucket.join("accepted-validation.json").exists());
        });
    }

    #[test]
    fn a_validation_and_a_recheck_that_overlap_both_keep_their_line() {
        const OLD: &str = "Accepted findings re-checked: 9 resolved.";
        const NEW: &str = "Accepted findings re-checked: 1 resolved.";
        let review = STORED_SUMMARY.trim_end();
        for contract in [
            ArtifactContract::ValidateReview,
            ArtifactContract::ValidateComments,
        ] {
            for (launched, now, expected) in [
                (
                    STORED_SUMMARY.to_string(),
                    format!("{review}\n\n{NEW}\n"),
                    format!("{review}\n\nRefresh.\n\n{NEW}\n"),
                ),
                (
                    format!("{review}\n\n{OLD}\n"),
                    format!("{review}\n\n{NEW}\n"),
                    format!("{review}\n\nRefresh.\n\n{NEW}\n"),
                ),
                (
                    format!("{review}\n\n{OLD}\n"),
                    "A newer review.\n".to_string(),
                    "A newer review.\n\nRefresh.\n".to_string(),
                ),
                (
                    format!("{OLD}\n"),
                    "A newer review.\n".to_string(),
                    "A newer review.\nRefresh.\n".to_string(),
                ),
            ] {
                with_summary_bucket(|bucket| {
                    let summary = bucket.join("summary.md");
                    std::fs::write(&summary, &launched).unwrap();
                    let validation = Validation::launch(contract.clone(), bucket);
                    let gap = if launched.contains(OLD) { "" } else { "\n" };
                    validation.answer(&format!("{launched}{gap}Refresh.\n"));
                    std::fs::write(&summary, &now).unwrap();
                    let report = validation.commit(bucket);
                    assert_eq!(std::fs::read_to_string(&summary).unwrap(), expected);
                    assert!(report.dropped.is_empty(), "{report:?}");
                });
            }
        }
    }

    #[test]
    fn a_later_validation_keeps_the_recheck_line_and_a_new_recheck_replaces_it() {
        let tmp = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let (bucket, staging) = accepted_bucket(tmp.path());
            let hash = er_core::hash::compute_diff_hash(PLACED_DIFF);
            write_recheck(&staging, &hash);
            commit_recheck(&staging, &bucket).unwrap();
            commit_recheck(&staging, &bucket).unwrap();
            std::fs::write(
                staging.join("validation.json"),
                serde_json::json!({"version": 1, "diff_hash": hash, "review_created_at": "t0",
                    "created_at": "t1", "outcomes": []})
                .to_string(),
            )
            .unwrap();
            std::fs::write(staging.join("summary.md"), "Refresh: 0 removed\n").unwrap();
            commit(ArtifactContract::ValidateReview, &staging, &bucket);

            let summary = std::fs::read_to_string(bucket.join("summary.md")).unwrap();
            assert!(summary.starts_with("Refresh: 0 removed\n\n"), "{summary}");
            assert_eq!(summary.matches("re-checked").count(), 1, "{summary}");
        });
    }

    #[test]
    fn a_recheck_leaves_an_unreadable_summary_alone() {
        let tmp = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let (bucket, staging) = accepted_bucket(tmp.path());
            let unreadable: &[u8] = &[0xff, 0xfe, 0x00];
            std::fs::write(bucket.join("summary.md"), unreadable).unwrap();
            write_recheck(&staging, &er_core::hash::compute_diff_hash(PLACED_DIFF));
            commit_recheck(&staging, &bucket).unwrap();
            assert!(bucket.join("accepted-validation.json").exists());
            assert_eq!(
                std::fs::read(bucket.join("summary.md")).unwrap(),
                unreadable
            );
        });
    }

    #[test]
    fn a_recheck_of_another_diff_or_over_an_unreadable_record_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        er_store::root::with_test_storage_root(tmp.path(), || {
            let (bucket, staging) = accepted_bucket(tmp.path());
            write_recheck(&staging, "another");
            assert!(commit_recheck(&staging, &bucket).is_err());
            assert!(!bucket.join("accepted-validation.json").exists());

            write_recheck(&staging, &er_core::hash::compute_diff_hash(PLACED_DIFF));
            std::fs::write(bucket.join("accepted-validation.json"), "{broken").unwrap();
            assert!(commit_recheck(&staging, &bucket).is_err());
            assert_eq!(
                std::fs::read(bucket.join("accepted-validation.json")).unwrap(),
                b"{broken"
            );
        });
    }
}
