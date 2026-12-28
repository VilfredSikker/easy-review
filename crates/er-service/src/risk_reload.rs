use std::sync::Arc;

use er_core::task_target::BackgroundTaskTarget;
use er_protocol::TaskJob;

pub fn reload_risk_rules(
    tabs: &crate::TabsView,
    target: &BackgroundTaskTarget,
    settings: &crate::SettingsHandle,
    content: impl Fn(&crate::TabEntry) -> Option<Arc<crate::TabContent>>,
    refresh: impl Fn(&crate::TabEntry),
) -> Result<(), crate::WorkspaceError> {
    let mut on_repo: Vec<_> = tabs
        .tabs
        .iter()
        .filter(|entry| entry.descriptor.repo_root == target.repo_root)
        .collect();
    on_repo.sort_by_key(|entry| Some(entry.key) != tabs.active);
    let paths = on_repo
        .iter()
        .find_map(|entry| content(entry))
        .map(|content| content.diff.files.iter().map(|f| f.path.clone()).collect())
        .unwrap_or_default();
    let load = crate::SettingsCommand::LoadRiskRules {
        repo_root: target.repo_root.clone(),
        remote_repo: target.remote_repo.clone(),
        paths,
    };
    let loaded = settings.send_and_wait(load);
    for entry in on_repo {
        refresh(entry);
    }
    loaded.map(drop)
}

pub fn committed_importance(row: &TaskJob) -> bool {
    row.kind == er_agent::prompts::IMPORTANCE_TASK_KIND && row.status == "done"
}
