use serde::Serialize;

use crate::ai_state::{project_visible_findings, AiState};
use crate::pr_bot_post::{PrBotFindingInput, SummaryInput};
use crate::relocate::Side;
use crate::review::{Confidence, FindingMark};
use crate::review_flow::{plan_for_triage, FlowDepth};
use crate::triage::TriageReview;
use crate::workflow::{WorkflowKind, WorkflowOutcome, WorkflowRecord};

pub const DEFAULT_BOT_LOGIN: &str = "github-actions[bot]";

pub const EXIT_CLEAN: u8 = 0;
pub const EXIT_IMPORTANT: u8 = 1;
pub const EXIT_ERROR: u8 = 2;

pub const CI_TOKEN_VARS: [&str; 4] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewOutcome {
    pub complete: bool,
    pub depth: Option<WorkflowKind>,
    pub capped_from_deep: bool,
}

pub fn review_outcome(record: &WorkflowRecord, triage: Option<&TriageReview>) -> ReviewOutcome {
    let triage_depth = triage.and_then(plan_for_triage).map(|(depth, _)| depth);
    ReviewOutcome {
        complete: record.outcome == Some(WorkflowOutcome::Complete),
        depth: record.kind,
        capped_from_deep: triage_depth == Some(FlowDepth::Deep)
            && record.kind == Some(WorkflowKind::Standard),
    }
}

pub fn summary_notes(outcome: &ReviewOutcome) -> Vec<String> {
    let mut notes = Vec::new();
    if outcome.capped_from_deep {
        notes.push(
            "Triage asked for a Deep review; the PR bot ran Standard, since Deep needs a person to confirm its cost and accept its result.".to_string(),
        );
    }
    if !outcome.complete {
        notes.push("The review did not finish, so its findings were not graded.".to_string());
    }
    notes
}

pub fn confirmed_findings(ai: &AiState) -> Vec<PrBotFindingInput> {
    let Some(review) = ai.review.as_ref() else {
        return Vec::new();
    };
    let mut rows: Vec<PrBotFindingInput> = project_visible_findings(
        review
            .files
            .iter()
            .flat_map(|(path, file)| file.findings.iter().map(move |f| (path.as_str(), f))),
        &ai.arbiter_graded_keys,
    )
    .into_iter()
    .filter(|(_, finding)| finding.confidence == Confidence::Confirmed && !finding.resolved)
    .filter_map(|(path, finding)| {
        Some(PrBotFindingInput {
            file: path.to_string(),
            line_start: finding.line_start,
            line_end: finding.line_end,
            side: Side::New,
            title: finding.title.clone(),
            body: finding.description.clone(),
            mark: finding.mark()?,
        })
    })
    .collect();
    rows.sort_by(|a, b| (&a.file, a.line_start, &a.title).cmp(&(&b.file, b.line_start, &b.title)));
    rows
}

pub fn split_for_posting(
    findings: &[PrBotFindingInput],
    notes: Vec<String>,
) -> (Vec<PrBotFindingInput>, SummaryInput) {
    let important = findings
        .iter()
        .filter(|finding| finding.mark == FindingMark::Important)
        .cloned()
        .collect();
    let count = |mark| {
        findings
            .iter()
            .filter(|finding| finding.mark == mark)
            .count()
    };
    let summary = SummaryInput {
        nit_count: count(FindingMark::Nit),
        pre_existing_count: count(FindingMark::PreExisting),
        notes,
    };
    (important, summary)
}

pub fn exit_code(complete: bool, important: usize) -> u8 {
    if !complete {
        EXIT_ERROR
    } else if important > 0 {
        EXIT_IMPORTANT
    } else {
        EXIT_CLEAN
    }
}

pub fn has_credential_header(local_config: &str) -> bool {
    local_config.lines().any(|line| {
        let key = line.split_whitespace().next().unwrap_or_default();
        let key = key.to_ascii_lowercase();
        (key.starts_with("http.") && key.ends_with(".extraheader")) || key == "http.extraheader"
    })
}

pub fn provider_key_vars(command: &str) -> &'static [&'static str] {
    let name = command
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(command)
        .trim_end_matches(".exe");
    match name {
        "claude" => &["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN"],
        "codex" => &["OPENAI_API_KEY", "CODEX_API_KEY"],
        "gemini" => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        _ => &[],
    }
}

pub fn missing_provider_keys(
    providers: &[(String, String)],
    is_set: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut missing = Vec::new();
    for (provider_id, command) in providers {
        let vars = provider_key_vars(command);
        if vars.is_empty() || vars.iter().any(|var| is_set(var)) {
            continue;
        }
        let line = format!("{provider_id} needs one of {}", vars.join(", "));
        if !missing.contains(&line) {
            missing.push(line);
        }
    }
    missing
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReportFinding {
    pub file: String,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
    pub mark: &'static str,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PostedCounts {
    pub created: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub no_longer_raised: usize,
    pub duplicates_deleted: usize,
    pub summary: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrBotReport {
    pub repo: String,
    pub pr: u64,
    pub depth: Option<&'static str>,
    pub capped_from_deep: bool,
    pub complete: bool,
    pub important: usize,
    pub nit: usize,
    pub pre_existing: usize,
    pub findings: Vec<ReportFinding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub posted: Option<PostedCounts>,
}

impl PrBotReport {
    pub fn new(
        repo: String,
        pr: u64,
        outcome: &ReviewOutcome,
        findings: &[PrBotFindingInput],
    ) -> Self {
        let count = |mark| {
            findings
                .iter()
                .filter(|finding| finding.mark == mark)
                .count()
        };
        Self {
            repo,
            pr,
            depth: outcome.depth.map(|kind| match kind {
                WorkflowKind::Quick => "quick",
                WorkflowKind::Standard => "standard",
                WorkflowKind::Deep => "deep",
                WorkflowKind::Arena => "arena",
            }),
            capped_from_deep: outcome.capped_from_deep,
            complete: outcome.complete,
            important: count(FindingMark::Important),
            nit: count(FindingMark::Nit),
            pre_existing: count(FindingMark::PreExisting),
            findings: findings
                .iter()
                .map(|finding| ReportFinding {
                    file: finding.file.clone(),
                    line_start: finding.line_start,
                    line_end: finding.line_end,
                    mark: finding.mark.as_str(),
                    title: finding.title.clone(),
                    body: finding.body.clone(),
                })
                .collect(),
            posted: None,
        }
    }

    pub fn exit_code(&self) -> u8 {
        exit_code(self.complete, self.important)
    }

    pub fn text(&self) -> String {
        let mut lines = vec![format!(
            "{}#{}: {} important, {} nit, {} pre-existing ({}{})",
            self.repo,
            self.pr,
            self.important,
            self.nit,
            self.pre_existing,
            self.depth.unwrap_or("no depth"),
            if self.complete { "" } else { ", incomplete" }
        )];
        if self.capped_from_deep {
            lines.push("Triage asked for Deep; ran Standard.".to_string());
        }
        for finding in &self.findings {
            let location = match finding.line_start {
                Some(line) => format!("{}:{line}", finding.file),
                None => finding.file.clone(),
            };
            lines.push(format!("  [{}] {location} {}", finding.mark, finding.title));
        }
        if let Some(posted) = &self.posted {
            lines.push(format!(
                "Posted: {} created, {} updated, {} unchanged, {} no longer raised, {} duplicates deleted; summary {}",
                posted.created,
                posted.updated,
                posted.unchanged,
                posted.no_longer_raised,
                posted.duplicates_deleted,
                posted.summary
            ));
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::{ErFileReview, ErReview, Finding, RiskLevel};
    use crate::triage::{TriageVerdict, TriageVerdictPrimary};
    use crate::workflow::WorkflowHolder;

    fn finding(title: &str, severity: RiskLevel, confidence: Confidence) -> Finding {
        let mut finding: Finding = serde_json::from_value(serde_json::json!({
            "id": title,
            "severity": "low",
            "title": title,
            "description": format!("{title} body"),
            "line_start": 3,
        }))
        .unwrap();
        finding.severity = severity;
        finding.confidence = confidence;
        finding
    }

    fn state(findings: Vec<Finding>) -> AiState {
        let mut review: ErReview = serde_json::from_value(serde_json::json!({
            "version": 1,
            "diff_hash": "h",
        }))
        .unwrap();
        review.files.insert(
            "src/a.rs".into(),
            ErFileReview {
                risk: RiskLevel::Low,
                risk_reason: String::new(),
                summary: String::new(),
                findings,
            },
        );
        let mut state = AiState::default();
        state.review = Some(review);
        state
    }

    #[test]
    fn only_confirmed_unresolved_findings_with_a_mark_are_kept() {
        let mut resolved = finding("resolved", RiskLevel::High, Confidence::Confirmed);
        resolved.resolved = true;
        let mut pre = finding("pre", RiskLevel::High, Confidence::Confirmed);
        pre.pre_existing = true;
        let ai = state(vec![
            finding("important", RiskLevel::High, Confidence::Confirmed),
            finding("nit", RiskLevel::Low, Confidence::Confirmed),
            finding("tentative", RiskLevel::High, Confidence::Tentative),
            finding("info", RiskLevel::High, Confidence::Informational),
            finding("dropped", RiskLevel::High, Confidence::Dropped),
            resolved,
            pre,
        ]);
        let kept = confirmed_findings(&ai);
        let titles: Vec<_> = kept.iter().map(|f| (f.title.as_str(), f.mark)).collect();
        assert_eq!(
            titles,
            vec![
                ("important", FindingMark::Important),
                ("nit", FindingMark::Nit),
                ("pre", FindingMark::PreExisting),
            ]
        );
        let (post, summary) = split_for_posting(&kept, vec!["n".into()]);
        assert_eq!(post.len(), 1);
        assert_eq!(post[0].title, "important");
        assert_eq!(summary.nit_count, 1);
        assert_eq!(summary.pre_existing_count, 1);
        assert_eq!(summary.notes, vec!["n".to_string()]);
    }

    fn record(kind: WorkflowKind, outcome: Option<WorkflowOutcome>) -> WorkflowRecord {
        let mut record = WorkflowRecord::with_stages(
            Some(kind),
            "h",
            String::new(),
            WorkflowHolder {
                pid: 1,
                label: "t".into(),
            },
            Vec::new(),
        );
        record.outcome = outcome;
        record
    }

    fn triage(primary: TriageVerdictPrimary) -> TriageReview {
        let mut triage: TriageReview = serde_json::from_value(serde_json::json!({
            "version": 1,
            "diff_hash": "h",
        }))
        .unwrap();
        triage.verdict = TriageVerdict {
            primary,
            experts: vec!["security".into()],
            ..TriageVerdict::default()
        };
        triage
    }

    #[test]
    fn the_outcome_says_when_deep_was_capped_and_when_the_review_is_incomplete() {
        let arena = triage(TriageVerdictPrimary::Arena);
        let capped = review_outcome(
            &record(WorkflowKind::Standard, Some(WorkflowOutcome::Complete)),
            Some(&arena),
        );
        assert!(capped.complete && capped.capped_from_deep);
        assert_eq!(summary_notes(&capped).len(), 1);

        let expert = triage(TriageVerdictPrimary::Expert);
        let failed = review_outcome(
            &record(WorkflowKind::Standard, Some(WorkflowOutcome::Failed)),
            Some(&expert),
        );
        assert!(!failed.complete && !failed.capped_from_deep);
        assert_eq!(summary_notes(&failed).len(), 1);

        let running = review_outcome(&record(WorkflowKind::Quick, None), None);
        assert!(!running.complete);
    }

    #[test]
    fn exit_codes() {
        assert_eq!(exit_code(true, 0), EXIT_CLEAN);
        assert_eq!(exit_code(true, 2), EXIT_IMPORTANT);
        assert_eq!(exit_code(false, 0), EXIT_ERROR);
        assert_eq!(exit_code(false, 3), EXIT_ERROR);
    }

    #[test]
    fn a_stored_credential_header_is_found_in_any_case() {
        assert!(has_credential_header(
            "http.https://github.com/.extraheader AUTHORIZATION: basic xxx\n"
        ));
        assert!(has_credential_header(
            "HTTP.https://ghe.example/.ExtraHeader x\n"
        ));
        assert!(has_credential_header("http.extraheader x\n"));
        assert!(!has_credential_header(
            "core.bare false\nremote.origin.url x\n"
        ));
        assert!(!has_credential_header(""));
    }

    #[test]
    fn a_known_agent_cli_without_its_key_is_named() {
        let providers = vec![
            ("claude".to_string(), "/usr/bin/claude".to_string()),
            ("codex".to_string(), "codex".to_string()),
            ("custom".to_string(), "/bin/sh".to_string()),
            ("claude-2".to_string(), "claude".to_string()),
        ];
        let missing = missing_provider_keys(&providers, |var| var == "OPENAI_API_KEY");
        assert_eq!(
            missing,
            vec![
                "claude needs one of ANTHROPIC_API_KEY, CLAUDE_CODE_OAUTH_TOKEN".to_string(),
                "claude-2 needs one of ANTHROPIC_API_KEY, CLAUDE_CODE_OAUTH_TOKEN".to_string(),
            ]
        );
        assert!(missing_provider_keys(&providers, |_| true).is_empty());
    }
}
