//! OS handoffs for the TUI: unpacking the downloaded release with the system
//! `tar`.
//!
//! `er::agent_spawn` treats this module as the TUI's one place to launch a
//! program. Every call is a user-visible handoff, so it takes no agent slot.

use std::path::Path;
use std::process::{Command, ExitStatus, Output, Stdio};
use std::time::Duration;

const BUSY_TRIES: u32 = 20;

pub fn extract_tar_gz(archive: &Path, into: &Path) -> std::io::Result<ExitStatus> {
    Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(into)
        .status()
}

pub fn version_of(bin: &Path) -> std::io::Result<Output> {
    let mut tries = 0;
    loop {
        let ran = Command::new(bin)
            .arg("--version")
            .stdin(Stdio::null())
            .output();
        match ran {
            // ADR 0043
            Err(error)
                if error.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < BUSY_TRIES =>
            {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            ran => return ran,
        }
    }
}
