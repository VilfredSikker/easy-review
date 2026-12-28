use er_protocol::{RepoSetup, RepoSetupPlan, RepoSetupStatus};

pub const START_KEY: char = 'Y';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupPane {
    Offer,
    Progress,
    Summary,
    Failed,
    Waiting,
}

pub fn count(n: usize, one: &str) -> String {
    if n == 1 {
        format!("{n} {one}")
    } else {
        format!("{n} {one}s")
    }
}

pub fn agent_calls(plan: &RepoSetupPlan) -> String {
    count(plan.agent_calls as usize, "agent call")
}

pub fn reads(plan: &RepoSetupPlan) -> String {
    format!(
        "{} at {}@{}",
        count(plan.instruction_files.len(), "instruction file"),
        plan.default_branch,
        plan.commit
    )
}

pub fn changed_count(plan: &RepoSetupPlan) -> usize {
    plan.added.len() + plan.changed.len() + plan.removed.len()
}

pub fn startable(setup: &RepoSetup) -> bool {
    setup.plan.is_some()
        && !matches!(
            setup.status,
            RepoSetupStatus::Running | RepoSetupStatus::Checking | RepoSetupStatus::Unavailable
        )
}

pub fn description(setup: Option<&RepoSetup>) -> String {
    let Some(setup) = setup else {
        return "Open a local repository to set it up".into();
    };
    let plan = setup.plan.as_ref();
    match (setup.status, plan) {
        (RepoSetupStatus::Checking, _) => "Checking this repository…".into(),
        (RepoSetupStatus::Unavailable, _) => match setup.reason.as_deref() {
            Some(reason) if !reason.is_empty() => format!("Not available: {reason}"),
            _ => "Not available for this repository".into(),
        },
        (RepoSetupStatus::NeverSetUp, Some(plan)) => {
            format!("Not set up · {} to read {}", agent_calls(plan), reads(plan))
        }
        (RepoSetupStatus::NeverSetUp, None) => "Not set up".into(),
        (RepoSetupStatus::Stale, Some(plan)) => format!(
            "{} changed on {} · {}",
            count(changed_count(plan), "instruction file"),
            plan.default_branch,
            agent_calls(plan)
        ),
        (RepoSetupStatus::Stale, None) => "Instruction files changed".into(),
        (RepoSetupStatus::Current, Some(plan)) if plan.unchanged => {
            format!("Set up from {}@{}", plan.default_branch, plan.commit)
        }
        (RepoSetupStatus::Current, Some(plan)) => {
            format!("Set up · {} to restore what is missing", agent_calls(plan))
        }
        (RepoSetupStatus::Current, None) => "Set up".into(),
        (RepoSetupStatus::Running, _) => "Running…".into(),
        (RepoSetupStatus::Done, _) => "Finished — review what it wrote".into(),
        (RepoSetupStatus::Failed, _) => format!(
            "Failed: {}",
            setup.reason.as_deref().unwrap_or("see the task log")
        ),
    }
}

pub fn waiting(setup: &RepoSetup) -> String {
    description(Some(setup))
}
