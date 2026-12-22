use super::model::{
    ArenaConfig, ArenaFinding, ArenaRun, ArenaRunKind, ArenaScope, Ballot, CostEstimate,
    ReviewerRef, RoundLog, RunStatus, Verdict, Vote,
};
use super::orchestrator::resolve_reviewers;
use anyhow::Result;
use er_core::arena::merge::{propose_merge_candidates, raise_severity, severity_rank};
use er_core::config::ErConfig;
use er_core::experts::{expert_by_id, expert_hash_accepted};
use er_core::identity::finding_key;
use er_core::review::{ErReview, Finding};
use er_store::kinds::experts::load_expert_reviews;
use std::collections::{BTreeMap, HashMap};

pub fn dedupe_expert_findings(
    er_dir: &str,
    current_diff_hash: &str,
    review_hash: &str,
) -> Vec<ArenaFinding> {
    dedupe_flow_findings_filtered(er_dir, current_diff_hash, review_hash, false, None, None)
}

pub fn dedupe_flow_findings(
    er_dir: &str,
    current_diff_hash: &str,
    review_hash: &str,
    include_general: bool,
) -> Vec<ArenaFinding> {
    dedupe_flow_findings_filtered(
        er_dir,
        current_diff_hash,
        review_hash,
        include_general,
        None,
        None,
    )
}

pub(super) fn dedupe_flow_findings_filtered(
    er_dir: &str,
    current_diff_hash: &str,
    review_hash: &str,
    include_general: bool,
    source_lenses: Option<&[String]>,
    scope_paths: Option<&[String]>,
) -> Vec<ArenaFinding> {
    let (general, mut experts) = match scope_paths {
        Some(_) => (
            er_store::kinds::loader::load_composed_general(er_dir, current_diff_hash).0,
            er_store::kinds::loader::load_composed_experts(er_dir, current_diff_hash),
        ),
        None => (
            er_store::layout::read_found::<ErReview>(er_dir, ()),
            load_expert_reviews(er_dir),
        ),
    };
    experts.sort_by(|a, b| a.expert_id.cmp(&b.expert_id));
    let in_scope = |path: &str| scope_paths.is_none_or(|paths| paths.iter().any(|p| p == path));

    let mut out: Vec<ArenaFinding> = Vec::new();
    let allows = |lens: &str| source_lenses.is_none_or(|sources| sources.iter().any(|s| s == lens));
    if include_general && allows("general") {
        out.extend(
            read_general_findings(general, current_diff_hash, review_hash)
                .into_iter()
                .filter(|finding| in_scope(&finding.file)),
        );
    }
    for expert in experts {
        if !expert_hash_accepted(&expert, review_hash, current_diff_hash) {
            continue;
        }
        let Some(def) = expert_by_id(&expert.expert_id) else {
            continue;
        };
        if !allows(def.id) {
            continue;
        }
        for (path, file_review) in &expert.files {
            if !in_scope(path) {
                continue;
            }
            for finding in &file_review.findings {
                let id = finding_key(path, finding.line_start, finding.hunk_index, &finding.title);
                match out.iter_mut().find(|f| f.id == id) {
                    Some(existing) => {
                        if !existing.raised_by.iter().any(|r| r == def.id) {
                            existing.raised_by.push(def.id.to_string());
                        }
                        existing.pre_existing &= finding.pre_existing;
                        raise_severity(existing, 1, finding.severity);
                    }
                    None => out.push(from_expert_finding(path, finding, def.id, id)),
                }
            }
        }
    }

    propose_merge_candidates(&mut out);
    let mut collapsed = collapse_groups(out);
    for finding in &mut collapsed {
        finding.raised_by.sort();
    }
    collapsed
}

fn read_general_findings(
    review: Option<ErReview>,
    current_diff_hash: &str,
    review_hash: &str,
) -> Vec<ArenaFinding> {
    let Some(review) = review else {
        return Vec::new();
    };
    if review.diff_hash != current_diff_hash
        && (review_hash.is_empty() || review.diff_hash != review_hash)
    {
        return Vec::new();
    }

    let mut findings = Vec::new();
    for (file, file_review) in &review.files {
        for finding in &file_review.findings {
            if !finding.lens.is_empty() && finding.lens != "general" {
                continue;
            }
            let id = finding_key(file, finding.line_start, finding.hunk_index, &finding.title);
            findings.push(from_expert_finding(file, finding, "general", id));
        }
    }
    findings
}

pub fn contributing_lenses(findings: &[ArenaFinding]) -> Vec<String> {
    let mut lenses: Vec<&str> = findings
        .iter()
        .flat_map(|f| f.raised_by.iter().map(String::as_str))
        .collect();
    lenses.sort_unstable();
    lenses.dedup();
    lenses.into_iter().map(str::to_string).collect()
}

pub struct SeededRunParams {
    pub id: String,
    pub diff_hash: String,
    pub base_branch: String,
    pub branch_ref: String,
    pub scope: ArenaScope,
    pub arbiter: ReviewerRef,
    pub lens_providers: BTreeMap<String, ReviewerRef>,
    pub strict_provenance: bool,
}

pub fn build_seeded_run(
    config: &ErConfig,
    params: SeededRunParams,
    findings: Vec<ArenaFinding>,
) -> Result<ArenaRun> {
    let provider_id = config
        .ai_hub
        .default_provider
        .clone()
        .unwrap_or_else(|| params.arbiter.provider_id.clone());
    let model_id = config
        .ai_hub
        .default_model
        .clone()
        .unwrap_or_else(|| params.arbiter.model_id.clone());

    let refs: Vec<ReviewerRef> = contributing_lenses(&findings)
        .into_iter()
        .map(|lens| {
            let agent_kind = if lens == "general" {
                "general".to_string()
            } else {
                format!("expert:{lens}")
            };
            if params.strict_provenance {
                let captured = params.lens_providers.get(&lens).ok_or_else(|| {
                    anyhow::anyhow!("missing captured provider assignment for lens {lens}")
                })?;
                Ok(ReviewerRef {
                    provider_id: captured.provider_id.clone(),
                    model_id: captured.model_id.clone(),
                    agent_kind: Some(agent_kind),
                })
            } else {
                Ok(ReviewerRef {
                    provider_id: provider_id.clone(),
                    model_id: model_id.clone(),
                    agent_kind: Some(agent_kind),
                })
            }
        })
        .collect::<Result<Vec<_>>>()?;
    let reviewers = resolve_reviewers(config, &refs)?;

    Ok(ArenaRun {
        id: params.id,
        title: Some(format!("Validate {} expert findings", findings.len())),
        branch_ref: params.branch_ref,
        base_branch: params.base_branch,
        scope: params.scope,
        diff_hash: params.diff_hash,
        view_diff_hash: None,
        created_at: er_core::clock::now_rfc3339(),
        completed_at: None,
        status: RunStatus::Queued,
        config: ArenaConfig {
            reviewers: refs,
            rounds: 2,
            arbiter: params.arbiter,
            auto_accept_threshold: 0.75,
            scope: params.scope,
            files: None,
            run_kind: ArenaRunKind::Seeded,
            agent_kind: None,
            effort: config.ai_hub.default_effort.clone(),
        },
        reviewers,
        findings,
        accepted_finding_ids: Vec::new(),
        unsaved_verdicts: None,
        cost_estimate: CostEstimate {
            tokens_in: 0,
            tokens_out: 0,
            usd: 0.0,
        },
    })
}

fn from_expert_finding(path: &str, finding: &Finding, lens: &str, id: String) -> ArenaFinding {
    let mut severity_by_round = BTreeMap::new();
    severity_by_round.insert(1, finding.severity);
    ArenaFinding {
        id,
        file: path.to_string(),
        line: finding.line_start,
        hunk_index: finding.hunk_index,
        title: finding.title.clone(),
        body: finding.description.clone(),
        severity_by_round,
        raised_by: vec![lens.to_string()],
        verdict: Verdict::Pending,
        confidence: finding.confidence.score(),
        rationale: finding.suggestion.clone(),
        rounds: vec![RoundLog {
            n: 1,
            log: vec![Ballot {
                reviewer: lens.to_string(),
                vote: Vote::Propose,
                note: finding.description.clone(),
                merge_target: None,
            }],
        }],
        merge_candidates: Vec::new(),
        merged_children: Vec::new(),
        evidence: finding.evidence.clone(),
        override_: None,
        accepted_at: None,
        pre_existing: finding.pre_existing,
    }
}

fn collapse_groups(findings: Vec<ArenaFinding>) -> Vec<ArenaFinding> {
    let index: HashMap<&str, usize> = findings
        .iter()
        .enumerate()
        .map(|(i, f)| (f.id.as_str(), i))
        .collect();

    let mut edges: Vec<(usize, usize)> = Vec::new();
    for (i, finding) in findings.iter().enumerate() {
        for candidate in &finding.merge_candidates {
            if let Some(&j) = index.get(candidate.as_str()) {
                edges.push((i, j));
            }
        }
    }
    drop(index);

    let mut parent: Vec<usize> = (0..findings.len()).collect();
    for (i, j) in edges {
        let (ri, rj) = (root(&mut parent, i), root(&mut parent, j));
        if ri != rj {
            parent[ri] = rj;
        }
    }

    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..findings.len() {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }

    let mut slots: Vec<Option<ArenaFinding>> = findings.into_iter().map(Some).collect();
    let mut out = Vec::with_capacity(groups.len());
    for members in groups.into_values() {
        let group: Vec<ArenaFinding> = members
            .into_iter()
            .filter_map(|i| slots[i].take())
            .collect();
        match <[ArenaFinding; 1]>::try_from(group) {
            Ok([only]) => out.push(only),
            Err(group) => out.push(collapse_one(group)),
        }
    }
    out
}

fn root(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

fn collapse_one(mut group: Vec<ArenaFinding>) -> ArenaFinding {
    group.sort_by(|a, b| {
        let (sa, sb) = (worst_severity(a), worst_severity(b));
        severity_rank(sb)
            .cmp(&severity_rank(sa))
            .then_with(|| b.body.len().cmp(&a.body.len()))
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut survivor = group.remove(0);
    for child in group {
        for raiser in &child.raised_by {
            if !survivor.raised_by.contains(raiser) {
                survivor.raised_by.push(raiser.clone());
            }
        }
        for (round, severity) in &child.severity_by_round {
            raise_severity(&mut survivor, *round, *severity);
        }
        survivor.pre_existing &= child.pre_existing;
        survivor.merged_children.push(child);
    }

    survivor.merge_candidates.clear();
    for child in &mut survivor.merged_children {
        child.merge_candidates.clear();
    }
    survivor
}

fn worst_severity(finding: &ArenaFinding) -> er_core::review::RiskLevel {
    finding
        .severity_by_round
        .values()
        .copied()
        .max_by_key(|s| severity_rank(*s))
        .unwrap_or(er_core::review::RiskLevel::Info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review_flow::arena::model::ReviewerRunStatus;
    use serde_json::json;
    use std::path::Path;
    use tempfile::tempdir;

    const HASH: &str = "diff-hash";

    fn write_expert(er_dir: &Path, expert_id: &str, entries: &[(&str, &str, usize)]) {
        let mut by_file: BTreeMap<&str, Vec<serde_json::Value>> = BTreeMap::new();
        for (path, title, line) in entries {
            by_file.entry(path).or_default().push(json!({
                "id": format!("{expert_id}-1"),
                "severity": "medium",
                "title": title,
                "description": format!("{title} — body"),
                "line_start": line,
            }));
        }
        let files: serde_json::Map<String, serde_json::Value> = by_file
            .into_iter()
            .map(|(path, findings)| (path.to_string(), json!({ "findings": findings })))
            .collect();
        let sidecar = json!({
            "version": 1,
            "expert_id": expert_id,
            "diff_hash": HASH,
            "files": files,
        });
        er_store::sidecar_fixtures::write_sidecar_json_slot::<er_core::experts::ExpertReview>(
            er_dir,
            er_store::ExpertId::new(expert_id).unwrap(),
            sidecar,
        );
    }

    fn write_general(er_dir: &Path, hash: &str, title: &str, line: usize) {
        er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
            er_dir,
            json!({
                "version": 1,
                "diff_hash": hash,
                "files": { "src/a.rs": {
                    "risk": "medium",
                    "findings": [{
                        "id": "finding-1", "severity": "medium", "title": title,
                        "description": format!("{title} — body"), "line_start": line
                    }]
                }}
            }),
        );
    }

    #[test]
    fn from_expert_finding_carries_hunk_index() {
        let finding: Finding = serde_json::from_value(json!({
            "id": "security-1",
            "severity": "high",
            "title": "removed bounds check",
            "description": "the deleted guard let an index through",
            "line_start": null,
            "hunk_index": 1,
        }))
        .unwrap();

        let seeded = from_expert_finding("src/a.rs", &finding, "security", "id".into());

        assert_eq!(seeded.line, None);
        assert_eq!(seeded.hunk_index, Some(1));
    }

    fn expert_claim(id: &str, pre_existing: bool) -> Finding {
        serde_json::from_value(json!({
            "id": id,
            "severity": "high",
            "title": "unchecked input",
            "description": "the old parser trusts the length",
            "line_start": 4,
            "pre_existing": pre_existing,
        }))
        .unwrap()
    }

    #[test]
    fn from_expert_finding_carries_pre_existing() {
        let old = from_expert_finding(
            "src/a.rs",
            &expert_claim("s-1", true),
            "security",
            "a".into(),
        );
        let new = from_expert_finding(
            "src/a.rs",
            &expert_claim("s-2", false),
            "security",
            "b".into(),
        );

        assert!(old.pre_existing);
        assert!(!new.pre_existing);
    }

    #[test]
    fn collapse_keeps_pre_existing_only_when_all_members_agree() {
        let member = |id: &str, lens: &str, pre_existing: bool, partner: &str| {
            let mut finding =
                from_expert_finding("src/a.rs", &expert_claim(id, pre_existing), lens, id.into());
            finding.merge_candidates = vec![partner.to_string()];
            finding
        };

        let out = collapse_groups(vec![
            member("old-a", "security", true, "old-b"),
            member("old-b", "reliability", true, "old-a"),
            member("mixed-a", "security", true, "mixed-b"),
            member("mixed-b", "reliability", false, "mixed-a"),
        ]);

        let flag = |id: &str| out.iter().find(|f| f.id == id).map(|f| f.pre_existing);
        assert_eq!(out.len(), 2);
        assert_eq!(flag("old-a"), Some(true), "every member called it old");
        assert_eq!(
            flag("mixed-a"),
            Some(false),
            "one member tied it to the change"
        );
    }

    #[test]
    fn exact_duplicates_keep_pre_existing_only_when_every_raiser_says_so() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            for (expert_id, pre_existing) in [("security", true), ("reliability", false)] {
                er_store::sidecar_fixtures::write_sidecar_json_slot::<er_core::experts::ExpertReview>(
                    dir.path(),
                    er_store::ExpertId::new(expert_id).unwrap(),
                    json!({
                        "version": 1,
                        "expert_id": expert_id,
                        "diff_hash": HASH,
                        "files": { "src/a.rs": { "findings": [
                            {
                                "id": format!("{expert_id}-1"), "severity": "high",
                                "title": "unchecked input", "description": "body",
                                "line_start": 4, "pre_existing": pre_existing
                            },
                            {
                                "id": format!("{expert_id}-2"), "severity": "high",
                                "title": "stale cache entry", "description": "body",
                                "line_start": 400, "pre_existing": true
                            }
                        ] } },
                    }),
                );
            }

            let out = dedupe_expert_findings(dir.path().to_str().unwrap(), HASH, "");

            let flag = |title: &str| {
                out.iter()
                    .find(|f| f.title == title)
                    .map(|f| (f.raised_by.len(), f.pre_existing))
            };
            assert_eq!(out.len(), 2);
            assert_eq!(
                flag("unchecked input"),
                Some((2, false)),
                "one raiser tied it to the change"
            );
            assert_eq!(
                flag("stale cache entry"),
                Some((2, true)),
                "every raiser called it old"
            );
        });
    }

    #[test]
    fn general_and_expert_exact_duplicates_keep_both_raisers() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_general(dir.path(), HASH, "unchecked user input", 10);
            write_expert(
                dir.path(),
                "security",
                &[("src/a.rs", "unchecked user input", 10)],
            );
            let out = dedupe_flow_findings(dir.path().to_str().unwrap(), HASH, "", true);
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].raised_by, vec!["general", "security"]);
            assert_eq!(
                out[0].id,
                finding_key("src/a.rs", Some(10), None, "unchecked user input")
            );
        });
    }

    #[test]
    fn general_and_expert_fuzzy_duplicates_keep_both_raisers() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_general(dir.path(), HASH, "unvalidated input in cache key", 10);
            write_expert(
                dir.path(),
                "security",
                &[("src/a.rs", "unvalidated input in cache key.", 12)],
            );
            let out = dedupe_flow_findings(dir.path().to_str().unwrap(), HASH, "", true);
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].raised_by, vec!["general", "security"]);
        });
    }

    #[test]
    fn general_review_requires_accepted_hash_and_explicit_inclusion() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_general(dir.path(), "old-generation", "old claim", 10);
            assert!(dedupe_flow_findings(dir.path().to_str().unwrap(), HASH, "", true).is_empty());
            assert_eq!(
                dedupe_flow_findings(dir.path().to_str().unwrap(), HASH, "old-generation", true)
                    .len(),
                1
            );
            assert!(dedupe_flow_findings(
                dir.path().to_str().unwrap(),
                HASH,
                "old-generation",
                false
            )
            .is_empty());
        });
    }

    #[test]
    fn source_lenses_filter_before_exact_and_fuzzy_collapse() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_general(dir.path(), HASH, "unchecked user input", 10);
            write_expert(
                dir.path(),
                "security",
                &[("src/a.rs", "unchecked user input", 10)],
            );
            write_expert(
                dir.path(),
                "reliability",
                &[("src/a.rs", "another claim", 40)],
            );
            let sources = vec!["general".to_string()];
            let out = dedupe_flow_findings_filtered(
                dir.path().to_str().unwrap(),
                HASH,
                "",
                true,
                Some(&sources),
                None,
            );
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].raised_by, vec!["general"]);
        });
    }

    #[test]
    fn a_changes_only_run_verifies_only_the_overlay_rows_in_its_scope() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            er_store::sidecar_fixtures::write_sidecar_json::<er_core::review::ErReview>(
                dir.path(),
                json!({
                    "version": 1, "diff_hash": "old", "created_at": "t0",
                    "file_hashes": {"src/a.rs": "a0", "src/b.rs": "b0"},
                    "files": {
                        "src/a.rs": {"risk": "medium", "findings": [
                            {"id": "a", "severity": "medium", "title": "Old A", "line_start": 1}
                        ]},
                        "src/b.rs": {"risk": "medium", "findings": [
                            {"id": "b", "severity": "medium", "title": "Kept B", "line_start": 2}
                        ]}
                    }
                }),
            );
            er_store::sidecar_fixtures::write_sidecar_json::<er_core::scoped::ScopedReview>(
                dir.path(),
                json!({
                    "version": 1, "diff_hash": HASH,
                    "files": {"src/a.rs": {"risk": "medium", "findings": [
                        {"id": "n", "severity": "medium", "title": "New A", "line_start": 3}
                    ]}},
                    "scope_paths": ["src/a.rs"],
                    "base_diff_hash": "old", "base_created_at": "t0",
                    "host_stamped": true
                }),
            );
            er_store::sidecar_fixtures::write_sidecar_json::<er_core::review_rounds::ReviewRounds>(
                dir.path(),
                json!({"pending": {"diff_hash": HASH, "file_hashes": {"src/a.rs": "a1", "src/b.rs": "b0"}}}),
            );
            let sources = vec!["general".to_string()];
            let scope = vec!["src/a.rs".to_string()];
            let out = dedupe_flow_findings_filtered(
                dir.path().to_str().unwrap(),
                HASH,
                "",
                true,
                Some(&sources),
                Some(&scope),
            );
            let titles: Vec<&str> = out.iter().map(|f| f.title.as_str()).collect();
            assert_eq!(titles, ["New A"]);
        });
    }

    #[test]
    fn seeded_general_reviewer_kind_is_normalized() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_general(dir.path(), HASH, "general claim", 10);
            let findings = dedupe_flow_findings(dir.path().to_str().unwrap(), HASH, "", true);
            let mut config = ErConfig::default();
            crate::config::supplement_ai_hub(&mut config.ai_hub);
            let run = build_seeded_run(
                &config,
                SeededRunParams {
                    id: "run".into(),
                    diff_hash: HASH.into(),
                    base_branch: "main".into(),
                    branch_ref: "branch".into(),
                    scope: ArenaScope::Branch,
                    arbiter: ReviewerRef {
                        provider_id: "openai".into(),
                        model_id: "gpt".into(),
                        agent_kind: None,
                    },
                    lens_providers: BTreeMap::new(),
                    strict_provenance: false,
                },
                findings,
            )
            .unwrap();
            assert_eq!(
                run.config.reviewers[0].agent_kind.as_deref(),
                Some("general")
            );
        });
    }

    #[test]
    fn strict_security_only_seeded_run_requires_captured_assignment() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_expert(dir.path(), "security", &[("src/a.rs", "secure claim", 10)]);
            let findings = dedupe_expert_findings(dir.path().to_str().unwrap(), HASH, "");
            let mut config = ErConfig::default();
            crate::config::supplement_ai_hub(&mut config.ai_hub);
            let arbiter =
                crate::review_flow::arena::default_arbiter_from_hub(&config.ai_hub).unwrap();

            let missing = build_seeded_run(
                &config,
                SeededRunParams {
                    id: "strict-missing".into(),
                    diff_hash: HASH.into(),
                    base_branch: "main".into(),
                    branch_ref: "feature".into(),
                    scope: ArenaScope::Branch,
                    arbiter: arbiter.clone(),
                    lens_providers: BTreeMap::new(),
                    strict_provenance: true,
                },
                findings.clone(),
            );
            assert!(missing.unwrap_err().to_string().contains("security"));

            let provider_id = config
                .ai_hub
                .providers
                .keys()
                .find(|provider| provider.as_str() != arbiter.provider_id.as_str())
                .unwrap()
                .clone();
            let model_id = config.ai_hub.providers[&provider_id].models[0].id.clone();
            let assignment = ReviewerRef {
                provider_id: provider_id.clone(),
                model_id: model_id.clone(),
                agent_kind: None,
            };
            let run = build_seeded_run(
                &config,
                SeededRunParams {
                    id: "strict-security".into(),
                    diff_hash: HASH.into(),
                    base_branch: "main".into(),
                    branch_ref: "feature".into(),
                    scope: ArenaScope::Branch,
                    arbiter,
                    lens_providers: BTreeMap::from([("security".into(), assignment)]),
                    strict_provenance: true,
                },
                findings,
            )
            .unwrap();
            assert_eq!(run.config.reviewers.len(), 1);
            assert_eq!(run.config.reviewers[0].provider_id, provider_id);
            assert_eq!(run.config.reviewers[0].model_id, model_id);
            assert_eq!(
                run.config.reviewers[0].agent_kind.as_deref(),
                Some("expert:security")
            );
        });
    }

    #[test]
    fn the_same_claim_from_three_experts_collapses_to_one_row() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_expert(
                dir.path(),
                "security",
                &[("src/a.rs", "unchecked user input", 10)],
            );
            write_expert(
                dir.path(),
                "reliability",
                &[("src/a.rs", "unchecked user input", 10)],
            );
            write_expert(
                dir.path(),
                "patterns",
                &[("src/a.rs", "unchecked user input", 10)],
            );

            let out = dedupe_expert_findings(dir.path().to_str().unwrap(), HASH, "");

            assert_eq!(out.len(), 1, "one issue, one row");
            assert_eq!(
                out[0].raised_by,
                vec!["patterns", "reliability", "security"]
            );
            assert!(
                out[0].merged_children.is_empty(),
                "an identical id merges outright, with nothing left over"
            );
        });
    }

    #[test]
    fn near_duplicates_collapse_with_children_recorded() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_expert(
                dir.path(),
                "security",
                &[("src/a.rs", "unvalidated input in cache key", 10)],
            );
            write_expert(
                dir.path(),
                "reliability",
                &[("src/a.rs", "unvalidated input in cache key.", 12)],
            );

            let out = dedupe_expert_findings(dir.path().to_str().unwrap(), HASH, "");

            assert_eq!(out.len(), 1, "near-duplicates collapse");
            assert_eq!(out[0].raised_by, vec!["reliability", "security"]);
            assert_eq!(out[0].merged_children.len(), 1, "the other is recorded");
            assert!(
                out[0].merge_candidates.is_empty(),
                "the group is resolved, so the proposal would dangle"
            );
            assert!(out[0].merged_children[0].merge_candidates.is_empty());
        });
    }

    #[test]
    fn distinct_issues_stay_separate() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_expert(
                dir.path(),
                "security",
                &[
                    ("src/a.rs", "unchecked user input", 10),
                    ("src/a.rs", "missing timeout on retry", 40),
                ],
            );

            let out = dedupe_expert_findings(dir.path().to_str().unwrap(), HASH, "");

            assert_eq!(out.len(), 2);
            let titles: Vec<&str> = out.iter().map(|f| f.title.as_str()).collect();
            assert!(titles.contains(&"unchecked user input"));
            assert!(titles.contains(&"missing timeout on retry"));
        });
    }

    #[test]
    fn same_title_deleted_lines_in_two_hunks_stay_two_rows() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            er_store::sidecar_fixtures::write_sidecar_json_slot::<er_core::experts::ExpertReview>(
                dir.path(),
                er_store::ExpertId::new("security").unwrap(),
                json!({
                    "version": 1,
                    "expert_id": "security",
                    "diff_hash": HASH,
                    "files": { "src/a.rs": { "findings": [
                        {
                            "id": "security-1", "severity": "medium",
                            "title": "removed bounds check",
                            "description": "removed bounds check — body",
                            "hunk_index": 0
                        },
                        {
                            "id": "security-2", "severity": "medium",
                            "title": "removed bounds check",
                            "description": "removed bounds check — body",
                            "hunk_index": 2
                        }
                    ] } },
                }),
            );

            let out = dedupe_expert_findings(dir.path().to_str().unwrap(), HASH, "");

            assert_eq!(out.len(), 2, "different hunks, different findings");
            let mut hunks: Vec<Option<usize>> = out.iter().map(|f| f.hunk_index).collect();
            hunks.sort();
            assert_eq!(hunks, vec![Some(0), Some(2)]);
        });
    }

    #[test]
    fn the_same_title_in_different_files_never_merges() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_expert(
                dir.path(),
                "security",
                &[("src/a.rs", "missing null check", 10)],
            );
            write_expert(
                dir.path(),
                "reliability",
                &[("src/b.rs", "missing null check", 10)],
            );

            let out = dedupe_expert_findings(dir.path().to_str().unwrap(), HASH, "");

            assert_eq!(out.len(), 2, "same title, different file");
            assert!(out.iter().all(|f| f.raised_by.len() == 1));
        });
    }

    #[test]
    fn the_survivor_carries_the_worst_severity() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_expert(
                dir.path(),
                "security",
                &[("src/a.rs", "unvalidated input in cache key", 10)],
            );
            write_expert(
                dir.path(),
                "reliability",
                &[("src/a.rs", "unvalidated input in cache key.", 12)],
            );
            let mut reliability: er_core::experts::ExpertReview =
                er_store::sidecar_fixtures::read_sidecar_slot(
                    dir.path(),
                    er_store::ExpertId::new("reliability").unwrap(),
                );
            reliability
                .files
                .get_mut("src/a.rs")
                .expect("the reliability finding")
                .findings[0]
                .severity = er_core::review::RiskLevel::High;
            er_store::sidecar_fixtures::write_sidecar_slot(
                dir.path(),
                er_store::ExpertId::new("reliability").unwrap(),
                &reliability,
            );

            let out = dedupe_expert_findings(dir.path().to_str().unwrap(), HASH, "");

            assert_eq!(out.len(), 1);
            assert_eq!(
                out[0].severity_by_round.get(&1),
                Some(&er_core::review::RiskLevel::High)
            );
        });
    }

    #[test]
    fn sidecars_from_another_diff_are_skipped() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_expert(
                dir.path(),
                "security",
                &[("src/a.rs", "unchecked user input", 10)],
            );

            let out = dedupe_expert_findings(dir.path().to_str().unwrap(), "other-hash", "");

            assert!(out.is_empty());
        });
    }

    #[test]
    fn an_unregistered_expert_contributes_nothing() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_expert(
                dir.path(),
                "retired-lens",
                &[("src/a.rs", "unchecked user input", 10)],
            );

            let out = dedupe_expert_findings(dir.path().to_str().unwrap(), HASH, "");

            assert!(out.is_empty());
        });
    }

    #[test]
    fn a_title_collision_keeps_the_second_claims_text() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_expert(
                dir.path(),
                "security",
                &[("src/a.rs", "missing null check", 10)],
            );
            write_expert(
                dir.path(),
                "reliability",
                &[("src/a.rs", "missing null check", 400)],
            );

            let out = dedupe_expert_findings(dir.path().to_str().unwrap(), HASH, "");

            assert_eq!(out.len(), 2, "different anchors, different findings");
            let mut anchors: Vec<Option<usize>> = out.iter().map(|f| f.line).collect();
            anchors.sort();
            assert_eq!(anchors, vec![Some(10), Some(400)]);
            for finding in &out {
                assert_eq!(finding.raised_by.len(), 1, "each has its own raiser");
                assert!(finding.merged_children.is_empty());
            }
        });
    }

    #[test]
    fn the_same_claim_at_the_same_anchor_still_merges() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_expert(
                dir.path(),
                "security",
                &[("src/a.rs", "missing null check", 10)],
            );
            write_expert(
                dir.path(),
                "reliability",
                &[("src/a.rs", "missing null check", 10)],
            );

            let out = dedupe_expert_findings(dir.path().to_str().unwrap(), HASH, "");

            assert_eq!(out.len(), 1);
            assert_eq!(out[0].raised_by, vec!["reliability", "security"]);
        });
    }

    #[test]
    fn contributing_lenses_names_every_raiser_once() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_expert(
                dir.path(),
                "security",
                &[("src/a.rs", "unchecked input", 10)],
            );
            write_expert(
                dir.path(),
                "reliability",
                &[("src/a.rs", "unchecked input", 10)],
            );
            write_expert(
                dir.path(),
                "patterns",
                &[("src/b.rs", "missing null check", 5)],
            );

            let findings = dedupe_expert_findings(dir.path().to_str().unwrap(), HASH, "");
            let lenses = contributing_lenses(&findings);

            assert_eq!(lenses, vec!["patterns", "reliability", "security"]);
        });
    }

    #[test]
    fn contributing_lenses_is_empty_without_findings() {
        assert!(contributing_lenses(&[]).is_empty());
    }

    #[test]
    fn a_seeded_run_is_not_shaped_like_the_single_round_short_circuit() {
        let config = ErConfig::default();
        let findings = vec![];
        let run = build_seeded_run(
            &config,
            SeededRunParams {
                id: "arena-seeded-1".to_string(),
                diff_hash: HASH.to_string(),
                base_branch: "main".to_string(),
                branch_ref: "feature".to_string(),
                scope: ArenaScope::Branch,
                arbiter: ReviewerRef {
                    provider_id: "anthropic".to_string(),
                    model_id: "opus".to_string(),
                    agent_kind: None,
                },
                lens_providers: BTreeMap::new(),
                strict_provenance: false,
            },
            findings,
        )
        .expect("builds without providers in the hub");

        assert_eq!(run.config.run_kind, ArenaRunKind::Seeded);
        assert!(
            run.config.rounds >= 2,
            "a run with fewer than 2 rounds skips the arbiter entirely"
        );
        assert_eq!(run.status, RunStatus::Queued);
    }

    #[test]
    fn a_seeded_run_lists_its_contributing_experts_as_reviewers() {
        let dir = tempdir().unwrap();
        er_store::root::with_test_storage_root(dir.path(), || {
            write_expert(
                dir.path(),
                "security",
                &[("src/a.rs", "unchecked input", 10)],
            );
            write_expert(
                dir.path(),
                "testing",
                &[("src/b.rs", "no negative case", 4)],
            );
            let findings = dedupe_expert_findings(dir.path().to_str().unwrap(), HASH, "");

            let mut config = ErConfig::default();
            crate::config::supplement_ai_hub(&mut config.ai_hub);
            let provider_id = config
                .ai_hub
                .default_provider
                .clone()
                .expect("catalog names a default provider");
            let model_id = config
                .ai_hub
                .default_model
                .clone()
                .expect("catalog names a default model");

            let run = build_seeded_run(
                &config,
                SeededRunParams {
                    id: "arena-seeded-2".to_string(),
                    diff_hash: HASH.to_string(),
                    base_branch: "main".to_string(),
                    branch_ref: "feature".to_string(),
                    scope: ArenaScope::Branch,
                    arbiter: ReviewerRef {
                        provider_id,
                        model_id,
                        agent_kind: None,
                    },
                    lens_providers: BTreeMap::new(),
                    strict_provenance: false,
                },
                findings,
            )
            .expect("builds");

            assert_eq!(run.config.reviewers.len(), 2);
            let kinds: Vec<&str> = run
                .config
                .reviewers
                .iter()
                .filter_map(|r| r.agent_kind.as_deref())
                .collect();
            assert_eq!(kinds, vec!["expert:security", "expert:testing"]);
            assert!(run
                .reviewers
                .iter()
                .all(|r| matches!(r.status, ReviewerRunStatus::Ok)));
        });
    }
}
