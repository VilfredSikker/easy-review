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
    read_again_for_lagging_line: bool,
    jobs: Jobs,
}

impl JobsCache {
    // ADR 0073
    pub fn read(&mut self, tasks: &TaskHost, er_dir: &str, shows_log: bool) -> &Jobs {
        if shows_log {
            let stamp = stamp(tasks, er_dir);
            let same = self.stamp.as_ref() == Some(&stamp);
            if !same || self.read_again_for_lagging_line {
                self.jobs.log = tasks.bucket_log(er_dir).into_iter().map(entry).collect();
                self.stamp = Some(stamp);
                self.read_again_for_lagging_line = !same;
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, Sender};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use er_service::front_end::config::ErConfig;
    use er_service::test_support::er_agent::agent_run::AgentRunHandle;
    use er_service::test_support::er_core::task_target::BackgroundTaskTarget;
    use er_service::TaskHooks;

    use super::*;

    fn held(tasks: &TaskHost, bucket: &str) -> Sender<AgentLogEntry> {
        let config = Arc::new(ErConfig::default());
        let hooks = TaskHooks {
            ports: er_service::front_end::Ports::cli(),
            config: Arc::new(move || Arc::clone(&config)),
            notify: Arc::new(|_, _| {}),
            finished: Arc::new(|_| {}),
        };
        let target = BackgroundTaskTarget {
            repo_root: "/src/ledger".into(),
            er_dir: bucket.into(),
            branch_label: "main".into(),
            base_branch: "main".into(),
            scope: "branch".into(),
            pr_number: None,
            remote_repo: None,
            managed_local: false,
        };
        let mut lines = None;
        er_service::test_support::hold_agent(tasks, &hooks, target, "notes", |sender| {
            lines = Some(sender);
            let (done, result) = mpsc::channel();
            std::mem::forget(done);
            Ok(er_service::front_end::agent_prompt::AgentPromptRun {
                run: AgentRunHandle::new(),
                result,
                cost_usd_est: None,
            })
        })
        .expect("the task is held");
        lines.expect("the launcher got the sender")
    }

    fn say(tasks: &TaskHost, bucket: &str, lines: &Sender<AgentLogEntry>, text: &str) {
        lines
            .send(AgentLogEntry {
                timestamp: Instant::now(),
                command_name: Arc::from("notes"),
                source: AgentLogSource::Stdout,
                text: text.into(),
            })
            .expect("the task takes lines");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !tasks
            .bucket_log(bucket)
            .iter()
            .any(|line| line.text == text)
        {
            assert!(Instant::now() < deadline, "the line never landed");
            std::thread::yield_now();
        }
    }

    fn shown(
        cache: &mut JobsCache,
        tasks: &TaskHost,
        bucket: &str,
        shows_log: bool,
    ) -> Vec<String> {
        let jobs = cache.read(tasks, bucket, shows_log);
        jobs.log.iter().map(|line| line.text.clone()).collect()
    }

    #[test]
    fn the_log_is_read_again_once_after_the_stamp_moves_and_then_reused() {
        let storage = tempfile::tempdir().expect("a temp dir");
        er_service::test_support::er_store::root::with_process_test_storage_root(
            storage.path(),
            || {
                let dir = storage.path().join("bucket").to_string_lossy().into_owned();
                let bucket = dir.as_str();
                let tasks = TaskHost::default();
                let lines = held(&tasks, bucket);
                let mut cache = JobsCache::default();

                say(&tasks, bucket, &lines, "one");
                assert_eq!(shown(&mut cache, &tasks, bucket, true), ["one"]);
                say(&tasks, bucket, &lines, "two");
                assert_eq!(shown(&mut cache, &tasks, bucket, true), ["one", "two"]);

                tasks.drop_bucket_log(bucket);
                assert!(
                    shown(&mut cache, &tasks, bucket, true).is_empty(),
                    "read once more"
                );

                say(&tasks, bucket, &lines, "three");
                assert_eq!(shown(&mut cache, &tasks, bucket, true), ["three"]);
                assert_eq!(shown(&mut cache, &tasks, bucket, true), ["three"]);
                tasks.drop_bucket_log(bucket);
                assert_eq!(shown(&mut cache, &tasks, bucket, true), ["three"], "reused");

                assert!(shown(&mut cache, &tasks, bucket, false).is_empty());
                assert!(cache.jobs.log.is_empty() && cache.stamp.is_none());
                assert!(
                    shown(&mut cache, &tasks, bucket, true).is_empty(),
                    "read afresh"
                );
            },
        );
    }
}
