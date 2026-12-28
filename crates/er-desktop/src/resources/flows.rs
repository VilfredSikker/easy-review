use er_protocol::{
    Ack, ArenaRun, Command, ErError, ErErrorKind, Resource, ResourceChanged, ResourceKey,
    ResourceVersion, ReviewFlowAction,
};

use super::routed::Routed;
use crate::flow_service::{self, Control};
use crate::state::DesktopState;

pub fn run(
    desktop: &DesktopState,
    wire: er_protocol::TabKey,
    er_dir: &str,
    run_id: &str,
) -> Result<(u64, Resource), ErError> {
    let tab = flow_service::entry(desktop, Some(wire))?;
    let snapshot = flow_service::get_run(desktop, &tab, er_dir, run_id)?;
    let json = serde_json::to_string(&snapshot).map_err(|error| ErError {
        kind: ErErrorKind::Internal,
        message: format!("write the run as JSON: {error}"),
    })?;
    Ok((0, Resource::ReviewFlowRun(ArenaRun { json })))
}

pub fn apply(desktop: &DesktopState, command: Command) -> Routed {
    let Command::ReviewFlow {
        tab,
        er_dir,
        action,
    } = command
    else {
        return Routed::Other(command);
    };
    let control = match step(action) {
        Step::Accept {
            run_id,
            finding_ids,
        } => {
            let accepted = flow_service::entry(desktop, Some(tab)).and_then(|entry| {
                flow_service::accept(desktop, &entry, er_dir, run_id, finding_ids)
            });
            return Routed::Applied(
                accepted.map(|accepted| ack(desktop, tab, Some(accepted.to_string()))),
            );
        }
        Step::Control(control) => control,
    };
    let applied = crate::arena_service::tab(desktop, Some(tab))
        .and_then(|named| flow_service::run(desktop, &named, er_dir, control));
    Routed::Applied(applied.map(|()| ack(desktop, tab, None)))
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Control(Control),
    Accept {
        run_id: String,
        finding_ids: Vec<String>,
    },
}

pub(crate) fn step(action: ReviewFlowAction) -> Step {
    let control = match action {
        ReviewFlowAction::AcceptFindings {
            run_id,
            finding_ids,
        } => {
            return Step::Accept {
                run_id,
                finding_ids,
            }
        }
        ReviewFlowAction::Start { scope, full } => Control::Start { scope, full },
        ReviewFlowAction::Confirm => Control::Confirm,
        ReviewFlowAction::Decline => Control::Decline,
        ReviewFlowAction::Rerun => Control::Rerun,
        ReviewFlowAction::Cancel => Control::Cancel,
        ReviewFlowAction::SaveVerdicts { run_id } => Control::SaveVerdicts { run_id },
        ReviewFlowAction::RunStandard => Control::RunStandard,
    };
    Step::Control(control)
}

fn ack(desktop: &DesktopState, wire: er_protocol::TabKey, created: Option<String>) -> Ack {
    let annotations = flow_service::entry(desktop, Some(wire))
        .ok()
        .and_then(|entry| desktop.service.tab_content(entry.key, &entry.descriptor))
        .map_or(0, |content| {
            super::annotations::content_version(desktop, &content)
        });
    Ack {
        changed: vec![
            ResourceChanged {
                key: ResourceKey::Jobs,
                version: ResourceVersion(super::jobs::version(desktop)),
            },
            ResourceChanged {
                key: ResourceKey::Annotations { tab: wire },
                version: ResourceVersion(annotations),
            },
        ],
        created,
    }
}
