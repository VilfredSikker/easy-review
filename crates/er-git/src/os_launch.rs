use std::process::{Command, Stdio};

pub fn signal_group(leader: u32, signal: &str) {
    for bin in ["/bin/kill", "/usr/bin/kill"] {
        let ran = Command::new(bin)
            .args(["-s", signal, "--", &format!("-{leader}")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok();
        if ran {
            return;
        }
    }
}
