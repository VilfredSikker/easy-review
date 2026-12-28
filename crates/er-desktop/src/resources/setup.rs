use er_protocol::{
    Ack, Command, ErError, ErErrorKind, KnowledgeEdit, RepoSetupSettingsPatch, Resource,
    ResourceChanged, ResourceKey, ResourceVersion,
};
use er_service::{RepoSetupPatch, SettingsCommand};

use super::routed::Routed;
use crate::state::DesktopState;

pub fn apply(desktop: &DesktopState, command: Command) -> Routed {
    let setups = desktop.service.repo_setups();
    let (root, ran) = match command {
        Command::CheckRepoSetup { root, fresh } => {
            if fresh {
                setups.recheck(&root);
            } else {
                setups.check(&root);
            }
            (root, Ok(false))
        }
        Command::StartRepoSetup { root, commit } => {
            let hooks = crate::task_hooks::hooks(desktop);
            let ran = setups.start(&root, &commit, desktop.service.tasks(), &hooks);
            (root, ran.map(|_| true))
        }
        Command::ReadGithubFeedback { root } => {
            let hooks = crate::task_hooks::hooks(desktop);
            let ran = setups.read_again(&root, desktop.service.tasks(), &hooks);
            (root, ran.map(|_| true))
        }
        Command::DismissRepoSetup { root } => {
            let ran = setups.dismiss(&root);
            (root, ran.map(|()| false))
        }
        Command::AcceptRepoSetup { root } => {
            setups.accept(&root);
            (root, Ok(false))
        }
        other => return Routed::Other(other),
    };
    Routed::Applied(ran.map(|started| {
        let mut changed = vec![ResourceChanged {
            key: ResourceKey::RepoSetup { root },
            version: ResourceVersion(setups.revision()),
        }];
        if started {
            changed.push(ResourceChanged {
                key: ResourceKey::Jobs,
                version: ResourceVersion(super::jobs::version(desktop)),
            });
        }
        Ack {
            changed,
            created: None,
        }
    }))
}

pub fn repo_setup(desktop: &DesktopState, root: &str) -> (u64, Resource) {
    let setups = desktop.service.repo_setups();
    let version = setups.revision();
    (version, Resource::RepoSetup(Box::new(setups.view(root))))
}

pub fn undo_run(desktop: &DesktopState, remote: &str, run_id: &str) -> Result<(), ErError> {
    let config = crate::arena_service::config(desktop);
    let (owner, repo, outcome) = er_service::setup::undo::undo_setup_run_for(
        remote, run_id, &config,
    )
    .map_err(|message| ErError {
        kind: ErErrorKind::Refused,
        message,
    })?;
    if let Some(failed) = outcome.failed_message() {
        super::notice::tell_error(desktop, failed);
    }
    if let Some(missed) = outcome.missed {
        super::notice::tell_error(desktop, missed);
    }
    desktop.service.repo_setups().recheck_repo(&owner, &repo);
    Ok(())
}

pub fn set_settings(
    desktop: &DesktopState,
    remote: &str,
    settings: RepoSetupSettingsPatch,
) -> Result<(), ErError> {
    let threshold = settings.stale_threshold_pct.map(threshold).transpose()?;
    let patch = RepoSetupPatch {
        suggest_on_instruction_files: settings.suggest_on_instruction_files,
        suggest_on_out_of_date_docs: settings.suggest_on_out_of_date_docs,
        suggest_on_flagged_docs: settings.suggest_on_flagged_docs,
        github_feedback_agent_pass: settings.github_feedback_agent_pass,
    };
    let toggles = !patch.is_empty();
    save_suggest(desktop, patch)?;
    threshold.map_or(Ok(()), |pct| {
        super::knowledge::edit(desktop, remote, KnowledgeEdit::SetThreshold { pct }).map_err(
            |error| ErError {
                message: threshold_unsaved(&error.message, toggles),
                ..error
            },
        )
    })
}

fn threshold_unsaved(error: &str, toggles: bool) -> String {
    if toggles {
        format!("The suggest-again toggles were saved, but the stale threshold was not: {error}")
    } else {
        error.to_string()
    }
}

fn save_suggest(desktop: &DesktopState, patch: RepoSetupPatch) -> Result<(), ErError> {
    if patch.is_empty() {
        return Ok(());
    }
    desktop
        .service
        .settings()
        .send_and_wait(SettingsCommand::SetRepoSetup { patch })
        .map(|_| desktop.service.repo_setups().settings_moved())
        .map_err(|error| ErError {
            kind: ErErrorKind::Refused,
            message: format!("Repo setup settings were not saved: {error}"),
        })
}

fn threshold(pct: u32) -> Result<u8, ErError> {
    u8::try_from(pct)
        .ok()
        .filter(|pct| (1..=100).contains(pct))
        .ok_or_else(|| ErError {
            kind: ErErrorKind::Invalid,
            message: format!("the stale threshold is {pct}%; it must be between 1 and 100"),
        })
}
