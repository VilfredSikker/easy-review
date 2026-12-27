//! ADR 0074

use std::sync::Arc;

use er_protocol::ErError;
#[cfg(test)]
use er_service::front_end::agent_log::AgentLogEntry;
#[cfg(test)]
use er_service::front_end::agent_prompt::AgentPromptRun;
use er_service::front_end::task_target::BackgroundTaskTarget;
pub(crate) use er_service::tasks::refused;
#[cfg(test)]
use er_service::Launch;
use er_service::{Finished, TaskHooks};

use crate::state::DesktopState;

pub fn hooks(desktop: &DesktopState) -> TaskHooks {
    let (config, notify, finished) = (desktop.clone(), desktop.clone(), desktop.clone());
    TaskHooks {
        ports: desktop.ports.clone(),
        config: Arc::new(move || crate::arena_service::config(&config)),
        notify: Arc::new(move |message, long| {
            crate::resources::notice::tell(&notify, message, long);
        }),
        finished: Arc::new(move |task| on_finish(&finished, &task)),
    }
}

#[cfg(test)]
pub(crate) fn enqueue(desktop: &DesktopState, launch: Launch) -> Result<String, String> {
    er_service::test_support::enqueue(desktop.service.tasks(), &hooks(desktop), launch)
}

#[cfg(test)]
pub(crate) fn hold_agent(
    desktop: &DesktopState,
    target: BackgroundTaskTarget,
    name: &str,
    launch: impl FnOnce(std::sync::mpsc::Sender<AgentLogEntry>) -> anyhow::Result<AgentPromptRun>,
) -> Result<String, String> {
    er_service::test_support::hold_agent(
        desktop.service.tasks(),
        &hooks(desktop),
        target,
        name,
        launch,
    )
}

#[cfg(test)]
pub(crate) fn finish(desktop: &DesktopState, id: &str, result: Result<(), String>) {
    er_service::tasks::finish(desktop.service.tasks(), &hooks(desktop), id, result);
}

pub fn poll(desktop: &DesktopState) {
    er_service::tasks::poll(desktop.service.tasks(), &hooks(desktop));
}

pub fn cancel_queued(desktop: &DesktopState, id: &str) -> Result<(), ErError> {
    if !desktop.service.tasks().cancel_queued(id) {
        return Err(refused("Queued review not found (it may have started)"));
    }
    crate::resources::notice::tell(desktop, "review removed from queue".to_string(), false);
    Ok(())
}

pub fn cancel_running(desktop: &DesktopState, id: &str) -> Result<(), ErError> {
    if !desktop.service.tasks().stop(id) {
        return Err(refused("No running review with that id"));
    }
    Ok(())
}

fn on_finish(desktop: &DesktopState, task: &Finished<'_>) {
    let row = task.row;
    if er_service::risk_reload::committed_importance(row) {
        reload_risk_rules(desktop, task.target);
        crate::resources::notice::tell(
            desktop,
            "Risk rules committed — see the task log for its report".to_string(),
            true,
        );
    } else if er_service::setup::take_committed_setup(row) {
        reload_risk_rules(desktop, task.target);
    }
    if !task.agent {
        let config = crate::arena_service::config(desktop);
        if desktop
            .app_owner
            .file_tasks(&config.inbox, std::slice::from_ref(row))
        {
            desktop
                .desktop_revision
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

fn reload_risk_rules(desktop: &DesktopState, target: &BackgroundTaskTarget) {
    let service = &desktop.service;
    let reloaded = er_service::risk_reload::reload_risk_rules(
        &service.registry().tabs_view(),
        target,
        &service.settings(),
        |entry| service.tab_content(entry.key, &entry.descriptor),
        |entry| {
            crate::watcher::refresh(service, entry.key, &entry.descriptor, false);
        },
    );
    if let Err(error) = reloaded {
        log::warn!("reload risk rules after importance: {error}");
    }
}
