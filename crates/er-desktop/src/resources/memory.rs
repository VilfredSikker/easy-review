use er_protocol::{ErError, ErErrorKind, MemoryProposalAction};
use er_service::runs::RunTab;

use crate::state::DesktopState;

fn refused(message: String) -> ErError {
    ErError {
        kind: ErErrorKind::Refused,
        message,
    }
}

pub fn proposal(
    desktop: &DesktopState,
    remote: &str,
    action: MemoryProposalAction,
) -> Result<(), ErError> {
    if let Some(missed) = desktop
        .app_owner
        .decide_memory_proposal(remote, action)
        .map_err(refused)?
    {
        super::notice::tell_error(desktop, missed);
    }
    Ok(())
}

fn repo_name(remote: &str) -> String {
    let remote = remote.trim().to_ascii_lowercase();
    remote
        .strip_suffix(".git")
        .map_or_else(|| remote.clone(), str::to_string)
}

pub fn condense(desktop: &DesktopState, remote: &str) -> Result<(), ErError> {
    let wanted = repo_name(remote);
    let hooks = crate::task_hooks::hooks(desktop);
    let tabs = desktop.service.registry().tabs_view();
    let ordered = tabs
        .active
        .into_iter()
        .chain(tabs.tabs.iter().map(|entry| entry.key));
    for key in ordered {
        let Some(entry) = tabs.tabs.iter().find(|entry| entry.key == key) else {
            continue;
        };
        let Some(content) = desktop.service.tab_content(entry.key, &entry.descriptor) else {
            continue;
        };
        let held = er_service::memory_page::tab_remote(&*hooks.ports.git, &content.context);
        if held.is_some_and(|held| repo_name(&held) == wanted) {
            return er_service::runs::memory_condense(&RunTab {
                host: desktop.service.tasks(),
                hooks: &hooks,
                content: &content,
            });
        }
    }
    Err(refused(format!(
        "Open a tab of {} to learn memory from its dismissals",
        remote.trim()
    )))
}
