//! ADR 0067

use std::sync::atomic::Ordering;

use er_protocol::{ErError, ErErrorKind};
use er_service::front_end::arena::ArenaRunSnapshot;
use er_service::front_end::task_target::BackgroundTaskTarget;
use er_service::front_end::Ports;
use er_service::{
    AcceptanceDiff, Command, FlowCommand, FlowContext, Reply, TabEntry, TabsView, WorkspaceError,
};

use crate::arena_service::{self, ArenaTab};
use crate::service::actor_key;
use crate::state::DesktopState;
use er_service::ServiceHost;

fn tab_key(entry: &TabEntry) -> String {
    actor_key(&entry.descriptor)
}

fn error(kind: ErErrorKind, message: impl Into<String>) -> ErError {
    ErError {
        kind,
        message: message.into(),
    }
}

fn failed(error: impl std::fmt::Display) -> ErError {
    self::error(ErErrorKind::Refused, error.to_string())
}

pub fn entry(
    desktop: &DesktopState,
    wire: Option<er_protocol::TabKey>,
) -> Result<TabEntry, ErError> {
    let tabs = desktop.service.registry().tabs_view();
    let key = match wire {
        Some(wire) => er_service::resolve_tab_key(&tabs, wire)?,
        None => tabs
            .active
            .ok_or_else(|| error(ErErrorKind::NotFound, "no tab is open"))?,
    };
    tabs.tabs
        .iter()
        .find(|entry| entry.key == key)
        .cloned()
        .ok_or_else(|| error(ErErrorKind::NotFound, "no open tab has that key"))
}

pub fn context(desktop: &DesktopState, tab: &ArenaTab, scope: Option<&str>) -> FlowContext {
    let config = arena_service::config(desktop);
    er_service::flow_context(&desktop.ports, &tab.content, config, scope)
}

// ADR 0181
pub fn flow_key(desktop: &DesktopState, er_dir: &str, fallback: &TabEntry) -> String {
    desktop
        .service
        .flow_key(er_dir)
        .or_else(|| {
            let tabs = desktop.service.registry().tabs_view();
            tabs.tabs
                .iter()
                .find(|entry| {
                    arena_service::listed_bucket(desktop, entry).as_deref() == Some(er_dir)
                })
                .map(tab_key)
        })
        .unwrap_or_else(|| tab_key(fallback))
}

fn send(desktop: &DesktopState, key: &str, command: FlowCommand) -> Result<Reply, ErError> {
    let reply = desktop
        .service
        .send_and_wait(key, Command::Flow(command))
        .map_err(failed)?;
    desktop.desktop_revision.fetch_add(1, Ordering::Relaxed);
    Ok(reply)
}

fn control(
    desktop: &DesktopState,
    tab: &ArenaTab,
    er_dir: &str,
    command: FlowCommand,
) -> Result<(), ErError> {
    if tab.content.context.er_dir != er_dir {
        return Err(error(
            ErErrorKind::Refused,
            "The active review bucket changed. Refresh before controlling this review.",
        ));
    }
    let answer = desktop
        .service
        .send_and_wait(&tab_key(&tab.entry), Command::Flow(command));
    let note = answered(answer)?;
    desktop.desktop_revision.fetch_add(1, Ordering::Relaxed);
    if let Some(note) = note {
        crate::resources::notice::tell_info(desktop, note);
    }
    Ok(())
}

// ADR 0107
pub(crate) fn answered(answer: Result<Reply, WorkspaceError>) -> Result<Option<String>, ErError> {
    match answer {
        Ok(_) => Ok(None),
        Err(WorkspaceError::RoundRefused(refused)) => Ok(Some(refused.note())),
        Err(error) => Err(failed(error)),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Control {
    Start { scope: String, full: bool },
    Confirm,
    Decline,
    Rerun,
    Cancel,
    RunStandard,
    SaveVerdicts { run_id: String },
}

pub fn run(
    desktop: &DesktopState,
    tab: &ArenaTab,
    er_dir: String,
    control: Control,
) -> Result<(), ErError> {
    let command = match control {
        Control::Start { scope, full } => {
            let scope = er_service::runs::resolve_review_scope_in(&scope, tab.content.tab.mode)
                .map_err(failed)?;
            FlowCommand::Start {
                context: context(desktop, tab, Some(&scope)),
                scope,
                full,
            }
        }
        Control::Confirm => FlowCommand::Confirm {
            context: context(desktop, tab, None),
            er_dir: er_dir.clone(),
        },
        Control::Decline => FlowCommand::Decline {
            er_dir: er_dir.clone(),
        },
        Control::Rerun => {
            let scope = er_service::runs::resolve_review_scope_in("current", tab.content.tab.mode)
                .map_err(failed)?;
            FlowCommand::Rerun {
                context: context(desktop, tab, Some(&scope)),
                er_dir: er_dir.clone(),
                scope,
            }
        }
        Control::Cancel => FlowCommand::Cancel {
            er_dir: er_dir.clone(),
        },
        Control::SaveVerdicts { run_id } => FlowCommand::SaveVerdicts {
            er_dir: er_dir.clone(),
            run_id,
        },
        Control::RunStandard => FlowCommand::RunStandard {
            context: context(desktop, tab, None),
            er_dir: er_dir.clone(),
        },
    };
    self::control(desktop, tab, &er_dir, command)
}

pub fn accept(
    desktop: &DesktopState,
    fallback: &TabEntry,
    er_dir: String,
    run_id: String,
    finding_ids: Vec<String>,
) -> Result<usize, ErError> {
    let key = flow_key(desktop, &er_dir, fallback);
    let view = desktop.service.handle_for(&key).view();
    let current =
        er_service::acceptance_target(&view, &er_dir, &run_id).map(|target| AcceptanceDiff {
            diff: acceptance_diff(desktop, &target),
            target,
        });
    let command = FlowCommand::AcceptFindings {
        er_dir,
        run_id,
        finding_ids,
        current,
    };
    match send(desktop, &key, command)? {
        Reply::FlowAccepted { accepted, .. } => Ok(accepted),
        other => Err(error(
            ErErrorKind::Internal,
            format!("unexpected answer from the workspace: {other:?}"),
        )),
    }
}

pub(crate) fn acceptance_diff(
    desktop: &DesktopState,
    target: &BackgroundTaskTarget,
) -> Result<String, String> {
    let tabs = desktop.service.registry().tabs_view();
    let contents: Vec<_> = tabs
        .tabs
        .iter()
        .filter_map(|entry| desktop.service.tab_content(entry.key, &entry.descriptor))
        .collect();
    er_service::current_review_diff(&desktop.ports, contents.iter().map(AsRef::as_ref), target)
        .map_err(|error| format!("{error:#}"))
}

pub fn get_run(
    desktop: &DesktopState,
    fallback: &TabEntry,
    er_dir: &str,
    run_id: &str,
) -> Result<ArenaRunSnapshot, ErError> {
    let key = flow_key(desktop, er_dir, fallback);
    let config = arena_service::config(desktop);
    er_service::read_flow_run(
        &desktop.service.handle_for(&key).view(),
        &config,
        er_dir,
        run_id,
    )
    .map_err(failed)
}

pub fn reconcile_on_load(tabs: &TabsView, ports: &Ports, service: &ServiceHost) {
    let mut buckets: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for entry in &tabs.tabs {
        let Ok(bucket) = er_service::descriptor_bucket(&*ports.git, &entry.descriptor) else {
            continue;
        };
        let listed = buckets.entry(tab_key(entry)).or_default();
        if !listed.contains(&bucket) {
            listed.push(bucket);
        }
    }
    for (key, buckets) in buckets {
        let _ = service
            .handle_for(&key)
            .send(Command::Reconcile { buckets });
    }
}
