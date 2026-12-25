use er_protocol::{
    Ack, Command, ErError, RepoSetupSettingsPatch, Resource, ResourceChanged, ResourceKey,
    ResourceVersion,
};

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

pub fn undo_run(_desktop: &DesktopState, _remote: &str, _run_id: &str) -> Result<(), ErError> {
    Err(super::host::not_available_yet("undoing a setup run"))
}

pub fn set_settings(
    _desktop: &DesktopState,
    _remote: &str,
    _settings: RepoSetupSettingsPatch,
) -> Result<(), ErError> {
    Err(super::host::not_available_yet("repo setup settings"))
}
