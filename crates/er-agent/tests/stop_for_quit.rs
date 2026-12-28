#![cfg(unix)]

use std::path::Path;
use std::process::Command;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use er_agent::agent_run::{stop_all_for_quit, AgentRunHandle};
use er_agent::agent_slots::Workload;
use er_agent::decode::OutputProtocol;
use er_agent::job::{JobKind, JobRun, JobRunner, JobSpec, OutputContract};
use er_agent::provider::ProviderSpec;

fn job(script: &str, dir: &Path) -> JobSpec {
    JobSpec {
        kind: JobKind::Review,
        provider: ProviderSpec::new(
            "sh",
            vec!["-c".into(), script.into()],
            OutputProtocol::Plain,
            Duration::from_mins(5),
        ),
        prompt: String::new(),
        work_dir: dir.to_string_lossy().into_owned(),
        workload: Workload::Background,
        output: OutputContract::Stdout,
    }
}

fn pid_in(file: &Path) -> String {
    let started = Instant::now();
    loop {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        if text.ends_with('\n') {
            return text.trim().to_string();
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "no pid was written"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn alive(pid: &str) -> bool {
    let Ok(out) = Command::new("ps").args(["-o", "stat=", "-p", pid]).output() else {
        return false;
    };
    let stat = String::from_utf8_lossy(&out.stdout).trim().to_string();
    !stat.is_empty() && !stat.starts_with('Z')
}

fn ends_soon(pid: &str, what: &str) {
    let started = Instant::now();
    while alive(pid) {
        assert!(started.elapsed() < Duration::from_secs(5), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn quitting_kills_every_run_with_its_children_starts_no_more_and_records_no_outcome() {
    let dir = tempfile::tempdir().unwrap();
    let child = dir.path().join("child");
    let queued = dir.path().join("queued");
    let running = job(
        &format!("sleep 300 & echo $! > '{}'; wait", child.display()),
        dir.path(),
    );
    let left = dir.path().join("left");
    let leader = dir.path().join("leader");
    let finished = job(
        &format!(
            "sleep 300 & echo $! > '{}'; echo $$ > '{}'",
            left.display(),
            leader.display()
        ),
        dir.path(),
    );
    let waiting = job(&format!("touch '{}'", queued.display()), dir.path());

    let (outcomes, ended) = channel();
    let mut handles = Vec::new();
    for (spec, slots) in [(running, 1), (waiting, 1), (finished, 2)] {
        let handle = AgentRunHandle::new();
        handles.push(handle.clone());
        let outcomes = outcomes.clone();
        std::thread::spawn(move || {
            let run = JobRun {
                handle,
                progress: None,
                timer: None,
            };
            let result = JobRunner::new(slots, slots).run_controlled(&spec, run);
            let _ = outcomes.send(result.is_ok());
        });
        if handles.len() == 1 {
            assert!(alive(&pid_in(&child)));
        }
    }

    let (left, leader) = (pid_in(&left), pid_in(&leader));
    ends_soon(&leader, "the finished run's shell never ended");
    assert!(alive(&left));

    stop_all_for_quit();

    ends_soon(&pid_in(&child), "the agent's child outlived the quit");
    ends_soon(&left, "a finished run's leftover outlived the quit");
    assert!(
        ended.recv_timeout(Duration::from_secs(1)).is_err(),
        "a worker recorded an outcome while er was quitting"
    );
    assert!(!queued.exists(), "a queued agent started after the quit");
    assert!(
        handles.iter().all(|handle| !handle.is_cancelled()),
        "a quit was reported as the user's own stop"
    );
}
