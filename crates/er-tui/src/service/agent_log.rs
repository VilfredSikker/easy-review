//! The Log panel and the status bar's running commands, read from the
//! service's task host for the tab's bucket. The host keeps each bucket's
//! log after its tasks leave the list (ADR 0074).

use std::collections::{HashMap, HashSet};

use er_service::front_end::agent_log::{AgentLogEntry, AgentLogSource};
use er_service::front_end::TabKey;
use er_service::TaskHost;

use crate::screen::view;

#[derive(Default)]
pub struct Jobs {
    pub log: Vec<view::AgentLogEntry>,
    pub running: Vec<String>,
}

type Stamp = (String, Vec<(String, String, Option<u64>)>);

#[derive(Default)]
pub struct JobsCache {
    stamp: Option<Stamp>,
    settled: bool,
    jobs: Jobs,
}

impl JobsCache {
    pub fn read(&mut self, tasks: &TaskHost, er_dir: &str, shows_log: bool) -> &Jobs {
        if shows_log {
            let stamp = stamp(tasks, er_dir);
            let same = self.stamp.as_ref() == Some(&stamp);
            if !(same && self.settled) {
                self.jobs.log = tasks.bucket_log(er_dir).into_iter().map(entry).collect();
                self.stamp = Some(stamp);
                self.settled = same;
            }
        } else {
            self.stamp = None;
            self.jobs.log.clear();
        }
        self.jobs.running = running(tasks, er_dir);
        &self.jobs
    }
}

fn stamp(tasks: &TaskHost, er_dir: &str) -> Stamp {
    let rows = tasks
        .rows()
        .into_iter()
        .filter(|row| row.er_dir == er_dir)
        .map(|row| {
            let written = tasks.log_written(&row.id);
            (row.id, row.status, written)
        })
        .collect();
    (er_dir.to_string(), rows)
}

/// Whether a command runs on `er_dir`, so the open Log panel draws each
/// tick: an output line moves no row and sends no event.
pub fn any_running(tasks: &TaskHost, er_dir: &str) -> bool {
    !running(tasks, er_dir).is_empty()
}

fn running(tasks: &TaskHost, er_dir: &str) -> Vec<String> {
    tasks
        .rows()
        .into_iter()
        .filter(|row| row.er_dir == er_dir && row.status == "running")
        .map(|row| match row.kind.strip_prefix("expert:") {
            Some(id) => format!("expert-{id}"),
            None => row.kind,
        })
        .collect()
}

pub fn forget_closed(
    tasks: &TaskHost,
    ran: &mut HashMap<TabKey, String>,
    open: &HashSet<TabKey>,
    shown: &HashSet<String>,
) {
    ran.retain(|key, er_dir| {
        if open.contains(key) {
            return true;
        }
        if !shown.contains(er_dir.as_str()) {
            tasks.drop_bucket_log(er_dir);
        }
        false
    });
}

fn entry(entry: AgentLogEntry) -> view::AgentLogEntry {
    view::AgentLogEntry {
        timestamp: entry.timestamp,
        command_name: entry.command_name,
        source: match entry.source {
            AgentLogSource::Stdout => view::AgentLogSource::Stdout,
            AgentLogSource::Stderr => view::AgentLogSource::Stderr,
            AgentLogSource::Status => view::AgentLogSource::Status,
        },
        text: entry.text,
    }
}
