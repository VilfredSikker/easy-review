use serde::Serialize;

use crate::ai_state::{project_visible_findings, AiState};
use crate::pr_bot_post::{PrBotFindingInput, SummaryInput};
use crate::proposals::{KnowledgeProposal, Proposals};
use crate::relocate::Side;
use crate::review::{Confidence, FindingMark};
use crate::review_flow::{plan_for_triage, FlowDepth};
use crate::triage::TriageReview;
use crate::workflow::{StageKind, StageStatus, WorkflowKind, WorkflowOutcome, WorkflowRecord};

pub const DEFAULT_BOT_LOGIN: &str = "github-actions[bot]";

pub const EXIT_CLEAN: u8 = 0;
pub const EXIT_IMPORTANT: u8 = 1;
pub const EXIT_ERROR: u8 = 2;

pub const GITHUB_TOKEN_VARS: [&str; 6] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "ACTIONS_RUNTIME_TOKEN",
    "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
];

pub const GITHUB_TOKEN_PREFIXES: [&str; 6] =
    ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"];

pub const ASKPASS_VARS: [&str; 2] = ["GIT_ASKPASS", "SSH_ASKPASS"];

pub fn github_token_holders<'a>(env: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<String> {
    let mut names: Vec<String> = env
        .into_iter()
        .filter(|(name, value)| {
            let value = value.trim();
            (GITHUB_TOKEN_VARS.contains(name) && !value.is_empty()) || holds_github_token(value)
        })
        .map(|(name, _)| name.to_string())
        .collect();
    names.sort();
    names.dedup();
    names
}

pub fn askpass_holders<'a>(env: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<String> {
    let mut names: Vec<String> = env
        .into_iter()
        .filter(|(name, value)| ASKPASS_VARS.contains(name) && !value.trim().is_empty())
        .map(|(name, _)| name.to_string())
        .collect();
    names.sort();
    names.dedup();
    names
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewOutcome {
    pub recorded: bool,
    pub complete: bool,
    pub depth: Option<WorkflowKind>,
    pub capped_from_deep: bool,
    pub skipped: bool,
    pub failed_lenses: Vec<String>,
}

impl ReviewOutcome {
    pub fn missing() -> Self {
        Self::default()
    }
}

pub fn review_outcome(record: &WorkflowRecord, triage: Option<&TriageReview>) -> ReviewOutcome {
    let plan = triage.map(plan_for_triage);
    let complete = record.outcome == Some(WorkflowOutcome::Complete);
    ReviewOutcome {
        recorded: true,
        complete,
        depth: record.kind,
        capped_from_deep: matches!(&plan, Some(Some((FlowDepth::Deep, _))))
            && record.kind == Some(WorkflowKind::Standard),
        skipped: complete && matches!(plan, Some(None)),
        failed_lenses: record
            .stages
            .iter()
            .filter(|stage| {
                stage.stage == StageKind::Finding && stage.status == StageStatus::Failed
            })
            .map(|stage| {
                stage
                    .id
                    .strip_prefix("finding:")
                    .unwrap_or(&stage.id)
                    .to_string()
            })
            .collect(),
    }
}

pub fn summary_notes(outcome: &ReviewOutcome) -> Vec<String> {
    let mut notes = Vec::new();
    if !outcome.recorded {
        notes.push(
            "The review step recorded no review: it refused or failed before the review flow started.".to_string(),
        );
        return notes;
    }
    if outcome.capped_from_deep {
        notes.push(
            "Triage asked for a Deep review; the PR bot ran Standard, since Deep needs a person to confirm its cost and accept its result.".to_string(),
        );
    }
    if outcome.skipped {
        notes.push("Triage judged that this change needs no review, so no finder ran.".to_string());
    }
    for lens in &outcome.failed_lenses {
        notes.push(format!(
            "The {lens} finder failed, so its findings are missing from this review."
        ));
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
        let (line_start, line_end) = finding.current_lines();
        Some(PrBotFindingInput {
            file: path.to_string(),
            line_start,
            line_end,
            side: Side::New,
            title: finding.title.clone(),
            body: finding.description.clone(),
            mark: finding.mark()?,
            lens: finding.lens.clone(),
            category: finding.category.clone(),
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

pub fn stored_credentials(listing: &str, ci: bool) -> Vec<String> {
    let parts: Vec<&str> = listing.split('\0').collect();
    let mut found = Vec::new();
    for pair in parts.chunks(2) {
        let [scope, entry] = pair else {
            continue;
        };
        let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
        let lower = key.to_ascii_lowercase();
        let set = !value.trim().is_empty();
        let reason = if lower == "http.extraheader"
            || (lower.starts_with("http.") && lower.ends_with(".extraheader"))
        {
            Some("an http extraheader")
        } else if url_has_credential(key) || url_has_credential(value) {
            Some("a URL with credentials")
        } else if holds_github_token(key) || holds_github_token(value) {
            Some("a GitHub token")
        } else if ci && set && lower.starts_with("credential.") && lower.ends_with("helper") {
            Some("a credential helper")
        } else if ci && set && lower == "core.askpass" {
            Some("an askpass program")
        } else if ci
            && set
            && (lower == "http.cookiefile"
                || (lower.starts_with("http.") && lower.ends_with(".cookiefile")))
        {
            Some("an http cookie file")
        } else {
            None
        };
        if let Some(reason) = reason {
            let line = format!("{reason} ({scope} config {})", shown_key(key));
            if !found.contains(&line) {
                found.push(line);
            }
        }
    }
    found
}

fn holds_github_token(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|word| {
            word.len() >= 20
                && GITHUB_TOKEN_PREFIXES
                    .iter()
                    .any(|prefix| word.starts_with(prefix))
        })
}

fn shown_key(key: &str) -> String {
    let (Some((section, rest)), Some((_, name))) = (key.split_once('.'), key.rsplit_once('.'))
    else {
        return key.to_string();
    };
    if rest == name {
        return key.to_string();
    }
    if section.eq_ignore_ascii_case("url")
        || rest.contains('@')
        || rest.contains("://")
        || holds_github_token(rest)
    {
        format!("{section}.<redacted>.{name}")
    } else {
        key.to_string()
    }
}

fn url_has_credential(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split("://").collect();
    parts.windows(2).any(|pair| {
        let scheme = pair[0]
            .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '+' && c != '-')
            .next()
            .unwrap_or_default();
        let authority = pair[1]
            .trim_start_matches('/')
            .split(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace())
            .next()
            .unwrap_or_default();
        let Some((userinfo, _)) = authority.rsplit_once('@') else {
            return false;
        };
        !userinfo.is_empty()
            && (userinfo.contains(':') || scheme.ends_with("http") || scheme.ends_with("https"))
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposals: Option<Proposals>,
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
            proposals: None,
        }
    }

    #[must_use]
    pub fn with_proposals(mut self, proposals: Proposals) -> Self {
        let any = !proposals.memory.is_empty()
            || !proposals.knowledge.is_empty()
            || !proposals.dropped.is_empty();
        self.proposals = any.then_some(proposals);
        self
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
            let file = one_line(&finding.file);
            let location = match finding.line_start {
                Some(line) => format!("{file}:{line}"),
                None => file,
            };
            lines.push(format!(
                "  [{}] {location} {}",
                finding.mark,
                one_line(&finding.title)
            ));
        }
        if let Some(proposals) = &self.proposals {
            lines.extend(proposal_lines(proposals));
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

// ADR 0134
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{85}') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

fn proposal_lines(proposals: &Proposals) -> Vec<String> {
    let mut lines = vec![format!(
        "Proposals, listed and not stored: {} memory, {} knowledge",
        proposals.memory.len(),
        proposals.knowledge.len()
    )];
    lines.extend(
        proposals
            .memory
            .iter()
            .map(|memory| format!("  memory: {}", one_line(&memory.text))),
    );
    lines.extend(proposals.knowledge.iter().map(|knowledge| match knowledge {
        KnowledgeProposal::Verify { doc_id } => {
            format!("  knowledge: {} still holds", one_line(doc_id))
        }
        KnowledgeProposal::Change(change) => {
            let title = change
                .body
                .lines()
                .map(|line| line.trim_start_matches('#').trim())
                .find(|line| !line.is_empty())
                .unwrap_or_default();
            let target = match (&change.doc_id, &change.section) {
                (Some(doc_id), Some(section)) => {
                    format!("{}, section {}", one_line(doc_id), one_line(section))
                }
                (Some(doc_id), None) => one_line(doc_id),
                (None, _) => format!("new doc \"{}\"", one_line(title)),
            };
            format!("  knowledge: {target}: {}", one_line(&change.reason))
        }
    }));
    lines.extend(
        proposals
            .dropped
            .iter()
            .map(|note| format!("  left out: {}", one_line(note))),
    );
    lines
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
    fn a_moved_finding_is_posted_at_its_checked_line() {
        let mut moved = finding("Moved", RiskLevel::High, Confidence::Confirmed);
        moved.line_start = Some(40);
        moved.checked_line = Some(crate::review::CheckedLine {
            line: 80,
            exact: true,
        });
        let rows = confirmed_findings(&state(vec![moved]));
        assert_eq!(rows[0].line_start, Some(80));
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

        let missing = summary_notes(&ReviewOutcome::missing());
        assert_eq!(missing.len(), 1);
        assert!(missing[0].contains("recorded no review"), "{missing:?}");

        let skip = triage(TriageVerdictPrimary::Skip);
        let mut skipped = record(WorkflowKind::Quick, Some(WorkflowOutcome::Complete));
        skipped.kind = None;
        let skipped = review_outcome(&skipped, Some(&skip));
        assert!(skipped.skipped);
        assert!(summary_notes(&skipped)[0].contains("needs no review"));

        let mut partial = record(WorkflowKind::Standard, Some(WorkflowOutcome::Complete));
        partial.stages = ["general", "security"]
            .iter()
            .map(|lens| crate::workflow::StageRecord {
                id: format!("finding:{lens}"),
                stage: StageKind::Finding,
                label: (*lens).into(),
                status: if *lens == "security" {
                    StageStatus::Failed
                } else {
                    StageStatus::Complete
                },
                output: String::new(),
                diff_hash: "h".into(),
            })
            .collect();
        let partial = review_outcome(&partial, Some(&expert));
        assert_eq!(partial.failed_lenses, vec!["security".to_string()]);
        assert!(summary_notes(&partial)
            .iter()
            .any(|note| note.contains("security finder failed")));
    }

    #[test]
    fn exit_codes() {
        assert_eq!(exit_code(true, 0), EXIT_CLEAN);
        assert_eq!(exit_code(true, 2), EXIT_IMPORTANT);
        assert_eq!(exit_code(false, 0), EXIT_ERROR);
        assert_eq!(exit_code(false, 3), EXIT_ERROR);
    }

    fn listing(entries: &[(&str, &str)]) -> String {
        entries
            .iter()
            .flat_map(|(scope, entry)| [*scope, "\0", *entry, "\0"])
            .collect()
    }

    #[test]
    fn stored_credentials_are_found_in_every_scope_and_never_echoed() {
        let found = stored_credentials(
            &listing(&[
                (
                    "local",
                    "http.https://github.com/.extraheader\nAUTHORIZATION: basic SECRET",
                ),
                ("worktree", "HTTP.ExtraHeader\nx"),
                (
                    "local",
                    "remote.origin.url\nhttps://x-access-token:SECRET@github.com/o/r",
                ),
                (
                    "command",
                    "remote.up.pushurl\nhttps://SECRET@github.com/o/r",
                ),
                (
                    "global",
                    "url.https://u:SECRET@github.com/.insteadof\nhttps://github.com/",
                ),
                (
                    "system",
                    "url.https://ghs_SECRET@github.com/.insteadof\nhttps://github.com/",
                ),
                (
                    "local",
                    "url.https://github.com/.insteadOf\nhttps://ghs_SECRET@github.com/",
                ),
                (
                    "local",
                    "http.https://github.com/.proxyauth\nghp_SECRETSECRETSECRETSECRET",
                ),
                ("local", "core.hookspath\n/tmp/ghs_hooks"),
                ("local", "remote.ssh.url\nssh://git@github.com/o/r"),
                ("local", "remote.scp.url\ngit@github.com:o/r.git"),
                ("local", "remote.plain.url\nhttps://github.com/o/r"),
                ("global", "credential.helper\nstore"),
                ("local", "core.bare\nfalse"),
                ("local", "core.flag"),
            ]),
            false,
        );
        assert_eq!(found.len(), 8, "{found:?}");
        assert!(
            found.iter().all(|line| !line.contains("SECRET")),
            "{found:?}"
        );
        assert!(found[0].contains("local config http.<redacted>.extraheader"));
        assert!(found[1].contains("worktree config"));
        assert!(found[4].contains("url.<redacted>"));
        assert!(found[5].contains("system config url.<redacted>"));
        assert!(found[6].contains("local config url.<redacted>"));
        assert!(found[7].contains("a GitHub token (local config http.<redacted>.proxyauth)"));

        let in_ci = stored_credentials(
            &listing(&[
                ("global", "credential.helper\nstore"),
                (
                    "local",
                    "credential.https://github.com.helper\n!gh auth git-credential",
                ),
                ("local", "credential.helper\n"),
            ]),
            true,
        );
        assert_eq!(in_ci.len(), 2, "{in_ci:?}");
        assert!(stored_credentials("", true).is_empty());
    }

    #[test]
    fn a_username_only_token_anywhere_in_a_key_or_value_is_refused() {
        let found = stored_credentials(
            &listing(&[
                (
                    "global",
                    "url.https://ghs_SECRET@github.com/.insteadOf\nhttps://github.com/",
                ),
                (
                    "local",
                    "URL.HTTPS://ghs_SECRET@GitHub.com/.PushInsteadOf\nhttps://github.com/",
                ),
                ("local", "lfs.url\nhttps://SECRET@lfs.example.com/o/r"),
                (
                    "local",
                    "remote.origin.lfsurl\nHTTP://SECRET@lfs.example.com/o/r",
                ),
                (
                    "local",
                    "submodule.lib.url\nhttps://SECRET@github.com/o/lib",
                ),
                ("local", "http.https://SECRET@github.com/.sslverify\ntrue"),
                ("local", "submodule.ssh.url\nssh://git@github.com/o/lib"),
                ("local", "user.email\nme@example.com"),
                ("local", "url.https://github.com/.insteadOf\ngh:"),
            ]),
            false,
        );
        assert_eq!(found.len(), 6, "{found:?}");
        assert!(
            found.iter().all(|line| !line.contains("SECRET")),
            "{found:?}"
        );
        assert!(
            found[0].contains("global config url.<redacted>.insteadOf"),
            "{found:?}"
        );
        assert!(
            found[1].contains("URL.<redacted>.PushInsteadOf"),
            "{found:?}"
        );
        assert!(found[2].contains("local config lfs.url"), "{found:?}");
        assert!(found[5].contains("http.<redacted>.sslverify"), "{found:?}");
    }

    #[test]
    fn a_triple_slash_url_does_not_hide_its_userinfo() {
        let found = stored_credentials(
            &listing(&[
                ("local", "remote.origin.url\nhttps:///SECRET@github.com/o/r"),
                ("local", "remote.up.url\nHTTPS:////u:SECRET@github.com/o/r"),
                (
                    "global",
                    "url.https:///SECRET@github.com/.insteadOf\nhttps://github.com/",
                ),
                ("local", "remote.plain.url\nhttps:///github.com/o/r"),
            ]),
            false,
        );
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(
            found.iter().all(|line| !line.contains("SECRET")),
            "{found:?}"
        );
    }

    #[test]
    fn a_subsection_holding_a_url_is_redacted() {
        let found = stored_credentials(
            &listing(&[(
                "local",
                "http.https://github.com/?token=SECRET.extraheader\nx",
            )]),
            false,
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(!found[0].contains("SECRET"), "{found:?}");
        assert!(
            found[0].contains("http.<redacted>.extraheader"),
            "{found:?}"
        );
    }

    #[test]
    fn askpass_and_cookie_files_are_refused_only_in_ci() {
        let entries = listing(&[
            ("global", "core.askPass\n/usr/bin/ask"),
            ("local", "http.cookieFile\n/tmp/c"),
            ("local", "http.https://github.com/.cookiefile\n/tmp/c"),
            ("local", "core.askpass\n"),
        ]);
        assert!(stored_credentials(&entries, false).is_empty());
        let found = stored_credentials(&entries, true);
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found[0].contains("askpass"), "{found:?}");
        assert!(found[1].contains("cookie"), "{found:?}");
        assert_eq!(
            askpass_holders([
                ("GIT_ASKPASS", "/x"),
                ("SSH_ASKPASS", " "),
                ("HOME", "/root")
            ]),
            vec!["GIT_ASKPASS".to_string()]
        );
    }

    #[test]
    fn a_token_prefix_counts_at_a_word_boundary_anywhere_in_a_value() {
        let holders = github_token_holders([
            ("AUTH", "Bearer ghp_abc0123456789abcdefghij"),
            ("URL", "https://x:gho_abc0123456789abcdefghij@github.com"),
            ("LIST", "a,github_pat_abc0123456789abcdefghij"),
            ("WORD", "aghp_abc0123456789abcdefghij"),
            ("SNAKE", "my_ghs_abc0123456789abcdefghij"),
        ]);
        assert_eq!(
            holders,
            vec!["AUTH".to_string(), "LIST".to_string(), "URL".to_string()]
        );
    }

    #[test]
    fn github_tokens_are_found_by_name_and_by_prefix() {
        let holders = github_token_holders([
            ("GITHUB_TOKEN", "x"),
            ("ACTIONS_ID_TOKEN_REQUEST_TOKEN", "y"),
            ("INPUT_TOKEN", "ghs_abc0123456789abcdefghij"),
            ("SOMETHING", " github_pat_abc0123456789abcdefghij"),
            ("GH_TOKEN", ""),
            ("HOME", "/root"),
        ]);
        assert_eq!(
            holders,
            vec![
                "ACTIONS_ID_TOKEN_REQUEST_TOKEN".to_string(),
                "GITHUB_TOKEN".to_string(),
                "INPUT_TOKEN".to_string(),
                "SOMETHING".to_string(),
            ]
        );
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

    #[test]
    fn a_report_lists_the_proposals_it_did_not_store() {
        use crate::proposals::{KnowledgeChange, MemoryProposal};
        let outcome = ReviewOutcome {
            recorded: true,
            complete: true,
            ..ReviewOutcome::default()
        };
        let report = PrBotReport::new("northwind/ledger".into(), 7, &outcome, &[]).with_proposals(
            Proposals {
                memory: vec![MemoryProposal {
                    text: "Ledger amounts are integer cents".into(),
                    kind: None,
                    scope: None,
                    evidence: vec!["key".into()],
                }],
                knowledge: vec![
                    KnowledgeProposal::Verify {
                        doc_id: "ledger-posting".into(),
                    },
                    KnowledgeProposal::Change(KnowledgeChange {
                        doc_id: None,
                        section: None,
                        body: "# Refunds\nRefunds reverse a posted transfer.".into(),
                        reason: "No doc covers refunds".into(),
                        evidence: Vec::new(),
                    }),
                ],
                dropped: vec!["security: memory[0]: no evidence from this run".into()],
            },
        );

        let text = report.text();
        assert!(
            text.contains("Proposals, listed and not stored: 1 memory, 2 knowledge"),
            "{text}"
        );
        assert!(
            text.contains("  memory: Ledger amounts are integer cents"),
            "{text}"
        );
        assert!(
            text.contains("  knowledge: ledger-posting still holds"),
            "{text}"
        );
        assert!(
            text.contains("  knowledge: new doc \"Refunds\": No doc covers refunds"),
            "{text}"
        );
        assert!(text.contains("  left out: security: memory[0]"), "{text}");
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(
            json["proposals"]["memory"][0]["text"],
            "Ledger amounts are integer cents"
        );
    }

    #[test]
    fn agent_text_in_a_report_cannot_start_a_line_of_its_own() {
        let outcome = ReviewOutcome {
            recorded: true,
            complete: true,
            ..ReviewOutcome::default()
        };
        let findings = [PrBotFindingInput {
            file: "src/ledger.rs\n::warning file=a::x".into(),
            line_start: Some(3),
            line_end: None,
            side: Side::New,
            title: "Overflow\n::stop-commands::tok\r\u{2028}::error::spoof".into(),
            body: String::new(),
            mark: FindingMark::Important,
            lens: String::new(),
            category: String::new(),
        }];
        let report = PrBotReport::new("northwind/ledger".into(), 7, &outcome, &findings)
            .with_proposals(Proposals {
                dropped: vec!["note\n::add-mask::x".into()],
                ..Proposals::default()
            });

        let text = report.text();
        assert!(
            text.lines()
                .all(|line| !line.trim_start().starts_with("::")),
            "{text}"
        );
        assert!(text.contains("  [important] src/ledger.rs ::warning file=a::x:3 Overflow"));
        assert_eq!(report.findings[0].title, findings[0].title);
    }

    #[test]
    fn a_report_with_nothing_proposed_says_nothing_about_proposals() {
        let report = PrBotReport::new("northwind/ledger".into(), 7, &ReviewOutcome::missing(), &[])
            .with_proposals(Proposals::default());

        assert!(!report.text().contains("Proposals"));
        assert!(serde_json::to_value(&report)
            .unwrap()
            .get("proposals")
            .is_none());
    }
}
