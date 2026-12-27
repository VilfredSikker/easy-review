//! ADR 0074

use er_protocol::ErError;
use er_service::runs::diagram::DiagramAsk;
use er_service::runs::scoped::ScopedAsk;
use er_service::runs::RunTab;

use crate::state::DesktopState;
use crate::task_hooks as tasks;

pub fn review(
    desktop: &DesktopState,
    wire: Option<er_protocol::TabKey>,
    scope: String,
) -> Result<(), ErError> {
    on(desktop, wire, |run| er_service::runs::review(run, &scope))
}

pub fn tour(desktop: &DesktopState, wire: Option<er_protocol::TabKey>) -> Result<(), ErError> {
    on(desktop, wire, er_service::runs::tour)
}

pub fn importance(
    desktop: &DesktopState,
    wire: Option<er_protocol::TabKey>,
) -> Result<(), ErError> {
    on(desktop, wire, er_service::runs::importance)
}

pub fn memory_condense(
    desktop: &DesktopState,
    wire: Option<er_protocol::TabKey>,
) -> Result<(), ErError> {
    on(desktop, wire, er_service::runs::memory_condense)
}

pub fn diagram(
    desktop: &DesktopState,
    wire: Option<er_protocol::TabKey>,
    kind: String,
    custom_prompt: Option<String>,
) -> Result<(), ErError> {
    let ask = DiagramAsk::new(kind, custom_prompt)?;
    on(desktop, wire, |run| {
        er_service::runs::diagram::diagram(run, ask)
    })
}

pub fn expert(
    desktop: &DesktopState,
    wire: Option<er_protocol::TabKey>,
    scope: String,
    expert_id: String,
) -> Result<(), ErError> {
    on(desktop, wire, |run| {
        er_service::runs::expert(run, &scope, &expert_id)
    })
}

pub fn scoped(
    desktop: &DesktopState,
    wire: Option<er_protocol::TabKey>,
    scope: String,
    paths: Vec<String>,
    reviewers: Vec<String>,
    focus_prompt: Option<String>,
) -> Result<(), ErError> {
    let ask = ScopedAsk::new(scope, paths, reviewers, focus_prompt)?;
    on(desktop, wire, |run| {
        er_service::runs::scoped::scoped(run, ask)
    })
}

pub fn validate(
    desktop: &DesktopState,
    wire: Option<er_protocol::TabKey>,
    scope: String,
    accepted_only: bool,
) -> Result<(), ErError> {
    on(desktop, wire, |run| {
        if accepted_only {
            er_service::runs::validate_accepted(run, &scope)
        } else {
            er_service::runs::validate(run, &scope)
        }
    })
}

pub fn fix_findings(
    desktop: &DesktopState,
    wire: Option<er_protocol::TabKey>,
    finding_ids: Option<Vec<String>>,
) -> Result<(), ErError> {
    on(desktop, wire, |run| {
        er_service::runs::fix::fix_findings(run, finding_ids.as_deref())
    })
}

fn on(
    desktop: &DesktopState,
    wire: Option<er_protocol::TabKey>,
    plan: impl FnOnce(&RunTab<'_>) -> Result<(), ErError>,
) -> Result<(), ErError> {
    let tab = crate::arena_service::tab(desktop, wire)?;
    let hooks = tasks::hooks(desktop);
    plan(&RunTab {
        host: desktop.service.tasks(),
        hooks: &hooks,
        content: &tab.content,
    })
}
