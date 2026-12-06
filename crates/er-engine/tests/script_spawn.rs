#![cfg(target_os = "linux")]

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[test]
fn scripts_written_by_the_helper_run_while_another_thread_forks() {
    let dir = tempfile::tempdir().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let forker = {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let _ = Command::new("true").status();
            }
        })
    };

    let mut failures = Vec::new();
    for i in 0..50 {
        let path = dir.path().join(format!("fake-{i}.sh"));
        er_engine::test_support::write_executable_script(&path, "#!/bin/sh\nexit 0\n")
            .expect("write script");
        match Command::new(&path).status() {
            Ok(status) if status.success() => {}
            other => failures.push(format!("iteration {i}: {other:?}")),
        }
    }

    stop.store(true, Ordering::Relaxed);
    forker.join().unwrap();
    assert!(failures.is_empty(), "{failures:#?}");
}

const HANG_GUARD_ONLY: std::time::Duration = std::time::Duration::from_secs(30);

fn hold_open_for_writing_in_a_child_so_no_concurrent_fork_inherits_it(
    path: &std::path::Path,
    opened: &std::path::Path,
) -> std::io::Result<std::process::Child> {
    Command::new("sh")
        .arg("-c")
        .arg("exec 3>>\"$1\"; : > \"$2\"; exec sleep 30")
        .arg("sh")
        .arg(path)
        .arg(opened)
        .spawn()
}

#[test]
fn an_open_writer_makes_exec_fail_with_etxtbsy() {
    const ETXTBSY: i32 = 26;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("held.sh");
    let opened = dir.path().join("holder-opened");
    er_engine::test_support::write_executable_script(&path, "#!/bin/sh\nexit 0\n").unwrap();
    assert!(Command::new(&path).status().unwrap().success());

    let mut holder =
        hold_open_for_writing_in_a_child_so_no_concurrent_fork_inherits_it(&path, &opened)
            .expect("start the writing holder");

    let deadline = std::time::Instant::now() + HANG_GUARD_ONLY;
    while !opened.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "the holder never opened the script for writing"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let error = Command::new(&path)
        .status()
        .expect_err("exec must fail while the script is open for writing");
    assert_eq!(error.raw_os_error(), Some(ETXTBSY), "{error:?}");

    holder.kill().expect("kill the writer");
    holder.wait().expect("reap the writer");
    assert!(Command::new(&path).status().unwrap().success());
}
