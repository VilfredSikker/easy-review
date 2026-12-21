//! The run commands: review lenses, the tour, a diagram, the importance
//! ranking, scoped reviews, validation and a note sent to the agent. Each
//! names a tab, or takes the registry's active one, and hands that tab's
//! published content to er-service, which plans every run onto the task host
//! (ADR 0074).

use er_protocol::ErError;
use er_service::runs::diagram::DiagramAsk;
use er_service::runs::note::NoteAsk;
use er_service::runs::scoped::ScopedAsk;
use er_service::runs::RunTab;

use crate::state::DesktopState;
use crate::task_hooks as tasks;

/// Runs the general review lens on `scope`.
pub fn review(
    desktop: &DesktopState,
    wire: Option<er_protocol::TabKey>,
    scope: String,
) -> Result<(), ErError> {
    on(desktop, wire, |run| er_service::runs::review(run, &scope))
}

/// Generates the guided tour into the tour bucket of the view the tab shows.
pub fn tour(desktop: &DesktopState, wire: Option<er_protocol::TabKey>) -> Result<(), ErError> {
    on(desktop, wire, er_service::runs::tour)
}

/// Has the agent propose the repo's importance rules.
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

/// Generates one diagram; the host writes the agent's JSON into the
/// bucket's `diagrams/`.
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

/// Runs one expert lens on `scope`.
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

/// Runs `reviewers` over `paths`, or over the whole diff when `paths` is
/// empty, and tells the person who started.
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

/// Validates the review's findings and the eligible GitHub comments on
/// `scope`.
pub fn validate(
    desktop: &DesktopState,
    wire: Option<er_protocol::TabKey>,
    scope: String,
) -> Result<(), ErError> {
    on(desktop, wire, |run| er_service::runs::validate(run, &scope))
}

/// Hands note `note_id` and its replies to the agent to carry out in the
/// tab's working tree (ADR 0031), the note read from the tab's AI section.
pub fn send_note(
    desktop: &DesktopState,
    wire: Option<er_protocol::TabKey>,
    note_id: String,
) -> Result<(), ErError> {
    let ask = NoteAsk::new(note_id)?;
    on(desktop, wire, |run| {
        er_service::runs::note::send_note(run, ask)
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

/// Runs `plan` on the tab `wire` names, else the registry's active one, on
/// the desktop's task host.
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
