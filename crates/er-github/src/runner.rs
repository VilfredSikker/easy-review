use std::process::{Command, Output, Stdio};
use std::time::Duration;

use er_git::proc::CommandTimeoutExt;

#[derive(Debug, Clone)]
pub struct GhCall<'a> {
    pub args: &'a [String],
    pub dir: Option<&'a str>,
    pub timeout: Duration,
    pub max_stdout: Option<usize>,
    pub env: &'a [(&'a str, &'a str)],
}

pub trait GhRunner: Send + Sync {
    fn run(&self, call: &GhCall<'_>) -> std::io::Result<Output>;
    fn spawn_detached(&self, args: &[String], dir: Option<&str>) -> std::io::Result<()>;
}

pub struct ProcessRunner;

impl GhRunner for ProcessRunner {
    fn run(&self, call: &GhCall<'_>) -> std::io::Result<Output> {
        let mut cmd = Command::new("gh");
        cmd.args(call.args);
        for (key, value) in call.env {
            cmd.env(key, value);
        }
        if let Some(dir) = call.dir {
            cmd.current_dir(dir);
        }
        match call.max_stdout {
            Some(cap) => er_git::proc::run_with_bounded_stdout(
                &mut cmd,
                call.timeout,
                cap.saturating_add(16 * 1024),
            ),
            None => cmd.output_timed(call.timeout),
        }
    }

    fn spawn_detached(&self, args: &[String], dir: Option<&str>) -> std::io::Result<()> {
        let mut cmd = Command::new("gh");
        cmd.args(args);
        if let Some(dir) = dir {
            cmd.current_dir(dir);
        }
        let child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        drop(reap_on_a_thread(child));
        Ok(())
    }
}

fn reap_on_a_thread(mut child: std::process::Child) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let _ = child.wait();
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn the_detached_reaper_waits_for_the_child() {
        let child = Command::new("sh")
            .args(["-c", "sleep 0.3"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();

        let start = Instant::now();
        reap_on_a_thread(child).join().unwrap();

        assert!(
            start.elapsed() >= Duration::from_millis(250),
            "the reaper returned before the child exited after {:?}",
            start.elapsed()
        );
    }
}

pub mod testing {
    use super::{GhCall, GhRunner};
    use std::collections::VecDeque;
    use std::io;
    use std::process::{ExitStatus, Output};
    use std::sync::{Mutex, PoisonError};

    #[derive(Default)]
    pub struct ScriptedRunner {
        scripts: Mutex<VecDeque<(Vec<String>, io::Result<Output>)>>,
        calls: Mutex<Vec<Vec<String>>>,
        rate_limit_reads: Mutex<usize>,
        timeouts: Mutex<Vec<std::time::Duration>>,
    }

    impl ScriptedRunner {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn script(&self, args_prefix: &[&str], result: io::Result<Output>) -> &Self {
            let prefix: Vec<String> = args_prefix.iter().map(ToString::to_string).collect();
            self.scripts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push_back((prefix, result));
            self
        }

        pub fn calls(&self) -> Vec<Vec<String>> {
            self.calls
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }

        pub fn rate_limit_reads(&self) -> usize {
            *self
                .rate_limit_reads
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        }

        pub fn timeouts(&self) -> Vec<std::time::Duration> {
            self.timeouts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }

        pub fn output(exit: i32, stdout: impl Into<Vec<u8>>, stderr: impl Into<Vec<u8>>) -> Output {
            Output {
                status: exit_status(exit),
                stdout: stdout.into(),
                stderr: stderr.into(),
            }
        }
    }

    impl GhRunner for ScriptedRunner {
        fn run(&self, call: &GhCall<'_>) -> io::Result<Output> {
            let argv = argv(call.args);
            if argv[1..] == ["api", "rate_limit"] {
                *self
                    .rate_limit_reads
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) += 1;
            } else {
                self.calls
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(argv.clone());
            }
            self.timeouts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(call.timeout);
            let mut scripts = self.scripts.lock().unwrap_or_else(PoisonError::into_inner);
            let index = scripts.iter().position(|(prefix, _)| {
                argv.len() >= prefix.len()
                    && prefix
                        .iter()
                        .zip(argv.iter())
                        .all(|(expected, actual)| expected == actual)
            });
            match index.and_then(|index| scripts.remove(index)) {
                Some((_, result)) => result,
                None => Err(io::Error::other(format!("unscripted gh call: {argv:?}"))),
            }
        }

        fn spawn_detached(&self, args: &[String], _dir: Option<&str>) -> io::Result<()> {
            self.calls
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(argv(args));
            Ok(())
        }
    }

    fn argv(args: &[String]) -> Vec<String> {
        let mut argv = vec!["gh".to_string()];
        argv.extend(args.iter().cloned());
        argv
    }

    #[cfg(unix)]
    fn exit_status(code: i32) -> ExitStatus {
        use std::os::unix::process::ExitStatusExt;
        ExitStatus::from_raw(code << 8)
    }

    #[cfg(windows)]
    fn exit_status(code: i32) -> ExitStatus {
        use std::os::windows::process::ExitStatusExt;
        ExitStatus::from_raw(code as u32)
    }
}
