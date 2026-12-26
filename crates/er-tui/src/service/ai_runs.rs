//! The AI hub's run rows, the Verify and package hubs, and the prompts that
//! ask whether to clear a last run first. A run is planned on the service
//! host's worker and queued on its task host (ADR 0074): a key only asks for
//! it, and the reply says whether the planner took it.

use er_service::front_end::config::ErConfig;
use er_service::{Command, ReviewArtifact, RunRequest, TabContent};

use super::ai_picker::HubFacts;

/// A run that asks first when its last run left output behind: `y` clears
/// it and runs once the clear lands, `k` keeps it and runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rerun {
    Review,
    Questions,
    Notes,
}

impl Rerun {
    pub fn request(self) -> RunRequest {
        match self {
            Self::Review => RunRequest::Review {
                scope: "current".into(),
            },
            Self::Questions => RunRequest::Questions,
            Self::Notes => RunRequest::Notes,
        }
    }

    /// The clear `y` sends before the run.
    pub fn clear(self, content: &TabContent) -> Command {
        let context = content.context.clone();
        match self {
            Self::Review => Command::DeleteReviewArtifact {
                context,
                artifact: ReviewArtifact::Review,
            },
            Self::Questions => Command::ClearQuestionAnswers { context },
            Self::Notes => Command::ClearNoteReplies { context },
        }
    }

    /// Why `y` leaves the last output alone: a review of a diff with no
    /// file would clear and then find nothing to review. An ignored-only
    /// diff still clears first, since only the planner filters it.
    pub fn refused_before_clear(self, content: &TabContent) -> Option<String> {
        let empty = self == Self::Review && content.diff.files.is_empty();
        empty.then(|| self.refused("Nothing to review"))
    }

    pub fn refused(self, error: &str) -> String {
        let what = match self {
            Self::Review => "Review",
            Self::Questions => "Questions",
            Self::Notes => "Notes",
        };
        format!("{what} not started: {error}")
    }

    fn left_over(self, content: &TabContent) -> bool {
        let ai = &content.ai.state;
        match self {
            Self::Review => ai.review.is_some(),
            Self::Questions => ai.has_claude_answers(),
            Self::Notes => ai.has_claude_note_replies(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    Rerun(Rerun),
    Run(RunRequest),
}

pub enum Next {
    Ask(Rerun),
    Run(RunRequest),
}

pub fn next(start: Start, content: &TabContent) -> Next {
    match start {
        Start::Rerun(rerun) if rerun.left_over(content) => Next::Ask(rerun),
        Start::Rerun(rerun) => Next::Run(rerun.request()),
        Start::Run(request) => Next::Run(request),
    }
}

/// The start notice for a run the host tells nothing about: the tab
/// commands and named commands, which take no queue place. A queued run's
/// start or queue place comes from the host, and validate tells its own.
pub fn started(request: &RunRequest) -> Option<String> {
    let name = match request {
        RunRequest::Questions => "questions",
        RunRequest::Notes => "notes",
        RunRequest::Summary => "summary",
        RunRequest::Command { name, .. } => name,
        _ => return None,
    };
    Some(format!("{name} started..."))
}

pub struct Row {
    pub label: String,
    pub hint: String,
    pub description: String,
    pub enabled: bool,
    pub header: bool,
    pub choice: Option<Choice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Start(Start),
    Package(String),
}

fn row(label: &str, description: String, enabled: bool, choice: Option<Choice>) -> Row {
    Row {
        label: label.to_string(),
        hint: String::new(),
        description,
        enabled,
        header: false,
        choice,
    }
}

fn header(label: &str) -> Row {
    Row {
        header: true,
        ..row(label, String::new(), false, None)
    }
}

pub const FIX_FINDINGS: &str = "Fix open findings";

fn fix_row(open_must_fix: usize, via: &str) -> (String, bool, Start) {
    let description = match open_must_fix {
        0 => "No open must-fix findings".to_string(),
        n if n > er_service::runs::fix::FIX_CAP => format!(
            "Hand the first {} of {n} open must-fix findings to {via}",
            er_service::runs::fix::FIX_CAP
        ),
        1 => format!("Hand the open must-fix finding to {via}"),
        n => format!("Hand {n} open must-fix findings to {via}"),
    };
    let request = RunRequest::Fix { finding_ids: None };
    (description, open_must_fix > 0, Start::Run(request))
}

pub fn hub_row(label: &str, facts: &HubFacts, via: &str) -> Option<(String, bool, Start)> {
    let run = |request| Start::Run(request);
    Some(match label {
        FIX_FINDINGS => fix_row(facts.open_must_fix, via),
        "Triage branch" => (
            format!("Fast scan — first impression and review routing via {via}"),
            true,
            run(RunRequest::Triage),
        ),
        "Review work" => (
            if facts.has_review {
                format!("Full AI review via {via} (will ask to clear previous)")
            } else {
                format!("Full review: risk, order, checklist, summary via {via}")
            },
            true,
            Start::Rerun(Rerun::Review),
        ),
        "Generate summary" => (
            format!("Generate summary via {via}"),
            true,
            run(RunRequest::Summary),
        ),
        "Generate guided tour" => (
            if facts.has_tour {
                "Regenerate the guided tour for this branch / PR diff".into()
            } else {
                "AI-guided walkthrough: pillars + per-file reasons (adds the Guide tab)".into()
            },
            facts.has_diff,
            run(RunRequest::Tour),
        ),
        "Professor" => (
            "Learn the implementation — teaching insights, not a review".into(),
            true,
            run(RunRequest::Professor),
        ),
        "Validate review" => {
            let comments = facts.comment_count;
            let accepted = facts.accepted_to_validate;
            let parts: Vec<String> = [
                facts.has_review_json.then(|| "review findings".to_string()),
                (accepted > 0)
                    .then(|| format!("{accepted} accepted finding(s) from an earlier head")),
                (comments > 0).then(|| format!("{comments} GitHub comment(s)")),
            ]
            .into_iter()
            .flatten()
            .collect();
            let description = if parts.is_empty() {
                "Run review or add GitHub comments first".into()
            } else {
                format!("Re-verify {} via {via}", parts.join(" and "))
            };
            let request = RunRequest::Validate {
                scope: "current".into(),
            };
            (description, !parts.is_empty(), run(request))
        }
        "Answer questions" => (
            if facts.has_unanswered {
                format!("Answer unresolved questions via {via}")
            } else {
                "No unresolved questions".into()
            },
            facts.has_unanswered,
            Start::Rerun(Rerun::Questions),
        ),
        "Address notes" => (
            if facts.has_unaddressed {
                format!("Implement unresolved notes via {via}")
            } else {
                "No unresolved notes".into()
            },
            facts.has_unaddressed,
            Start::Rerun(Rerun::Notes),
        ),
        "Propose risk rules" => (
            "Agent reads the repo and writes its [risk] table".into(),
            true,
            run(RunRequest::Importance),
        ),
        _ => return None,
    })
}

pub fn expert_rows() -> Vec<Row> {
    er_service::front_end::ai::EXPERTS
        .iter()
        .map(|expert| {
            let request = RunRequest::Expert {
                scope: "current".into(),
                expert_id: expert.id.to_string(),
            };
            let choice = Choice::Start(Start::Run(request));
            row(expert.label, expert.description.into(), true, Some(choice))
        })
        .collect()
}

const COMMANDS: [(&str, &str); 4] = [
    ("Run tests", "test"),
    ("Run linter", "lint"),
    ("Type check", "typecheck"),
    ("Security scan", "security"),
];

fn command_row(label: &str, name: String, line: Option<String>, unset: &str) -> Row {
    let enabled = line.is_some();
    let description = line.clone().unwrap_or_else(|| unset.to_string());
    let choice =
        line.map(|shell_cmd| Choice::Start(Start::Run(RunRequest::Command { name, shell_cmd })));
    row(label, description, enabled, choice)
}

/// The Verify hub: the packages first when any are
/// configured, then the global `[commands]`.
pub fn verify_rows(config: &ErConfig) -> Vec<Row> {
    let mut rows = Vec::new();
    if config.has_packages() {
        rows.push(header("── Packages ──"));
        for (id, package) in &config.packages.items {
            let count = package.command_count();
            let label = package.label.clone().unwrap_or_else(|| id.clone());
            rows.push(Row {
                hint: id.clone(),
                ..row(
                    &label,
                    format!("{count} command(s) configured"),
                    count > 0,
                    Some(Choice::Package(id.clone())),
                )
            });
        }
        rows.push(header("── Global ──"));
    }
    let unset = "set in [commands] in the config hub (,)";
    for (label, name) in COMMANDS {
        let line = config.resolve_command(name);
        rows.push(command_row(label, name.to_string(), line, unset));
    }
    rows
}

pub fn package_rows(config: &ErConfig, id: &str) -> Option<(String, Vec<Row>)> {
    let package = config.packages.items.get(id)?;
    let unset = "set in [packages] in the global config.toml";
    let rows = COMMANDS
        .iter()
        .map(|(label, name)| {
            let line = config.resolve_package_command(id, name);
            command_row(label, format!("{id}/{name}"), line, unset)
        })
        .collect();
    let label = package.label.as_deref().unwrap_or(id);
    Some((format!("VERIFY / {label}"), rows))
}

/// The row the Verify hubs select first: the first live row, else the
/// first that is no header.
pub fn first_selected(rows: &[Row]) -> usize {
    rows.iter()
        .position(|row| !row.header && row.enabled)
        .or_else(|| rows.iter().position(|row| !row.header))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_row_disabled_without_open_must_fix() {
        let (description, enabled, start) = fix_row(0, "claude");
        assert!(!enabled);
        assert_eq!(description, "No open must-fix findings");
        assert_eq!(start, Start::Run(RunRequest::Fix { finding_ids: None }));
        let (description, enabled, _) = fix_row(3, "claude");
        assert!(enabled);
        assert_eq!(description, "Hand 3 open must-fix findings to claude");
        let (description, _, _) = fix_row(25, "claude");
        assert!(description.contains("first 20 of 25"));
    }
}
