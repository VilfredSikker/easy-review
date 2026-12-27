//! ADR 0093

use std::io::{Read, Write};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

pub const GH_TIMEOUT: Duration = Duration::from_secs(10);

pub const GIT_FETCH_TIMEOUT: Duration = Duration::from_secs(30);

pub const GIT_PUSH_TIMEOUT: Duration = Duration::from_mins(10);

pub const GIT_LOCAL_TIMEOUT: Duration = Duration::from_secs(20);

// ADR 0093
pub const GIT_LAZY_DIFF_TIMEOUT: Duration = Duration::from_mins(2);

// ADR 0093
const DESCENDANT_PIPE_GRACE: Duration = Duration::from_millis(500);

pub fn run_with_timeout(cmd: &mut Command, timeout: Duration) -> std::io::Result<Output> {
    run(cmd, timeout, None, kill_child)
}

pub fn run_with_input(
    cmd: &mut Command,
    input: Vec<u8>,
    timeout: Duration,
) -> std::io::Result<Output> {
    run(cmd, timeout, Some(input), kill_child)
}

pub fn run_group_with_timeout(cmd: &mut Command, timeout: Duration) -> std::io::Result<Output> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    if std::env::var_os("SSH_ASKPASS_REQUIRE").is_none() {
        cmd.env("SSH_ASKPASS_REQUIRE", "force");
    }
    run(cmd, timeout, None, kill_group)
}

fn kill_child(child: &mut Child) {
    let _ = child.kill();
}

fn kill_group(child: &mut Child) {
    #[cfg(unix)]
    for signal in ["TERM", "KILL"] {
        crate::os_launch::signal_group(child.id(), signal);
    }
    let _ = child.kill();
}

fn run(
    cmd: &mut Command,
    timeout: Duration,
    input: Option<Vec<u8>>,
    kill: fn(&mut Child),
) -> std::io::Result<Output> {
    let stdin = if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    };
    cmd.env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn()?;

    if let (Some(mut pipe), Some(input)) = (child.stdin.take(), input) {
        std::thread::spawn(move || {
            let _ = pipe.write_all(&input);
        });
    }

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_reader = spawn_chunk_reader(stdout_pipe);
    let stderr_reader = spawn_chunk_reader(stderr_pipe);

    let start = Instant::now();
    let status = loop {
        match child.try_wait()? {
            Some(status) => break status,
            None => {
                if start.elapsed() >= timeout {
                    kill(&mut child);
                    let _ = child.wait();
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        format!("command timed out after {}s", timeout.as_secs()),
                    ));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };

    let deadline = Instant::now() + DESCENDANT_PIPE_GRACE;
    Ok(Output {
        status,
        stdout: collect_until(&stdout_reader, deadline),
        stderr: collect_until(&stderr_reader, deadline),
    })
}

fn spawn_chunk_reader<R: Read + Send + 'static>(pipe: Option<R>) -> Receiver<Vec<u8>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let Some(mut pipe) = pipe else {
            return;
        };
        let mut chunk = vec![0; 64 * 1024];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => {
                    if sender.send(chunk[..read].to_vec()).is_err() {
                        break;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    });
    receiver
}

fn collect_until(chunks: &Receiver<Vec<u8>>, deadline: Instant) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match chunks.recv_timeout(left) {
            Ok(chunk) => out.extend_from_slice(&chunk),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return out,
        }
    }
}

pub fn run_with_bounded_stdout(
    cmd: &mut Command,
    timeout: Duration,
    max_bytes: usize,
) -> std::io::Result<Output> {
    cmd.env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn()?;
    let Some(pipe) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(std::io::Error::other("command stdout is unavailable"));
    };
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = pipe
            .take(max_bytes.saturating_add(1) as u64)
            .read_to_end(&mut bytes)
            .and_then(|_| {
                if bytes.len() > max_bytes {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "command output exceeds byte limit",
                    ))
                } else {
                    Ok(bytes)
                }
            });
        let _ = sender.send(result);
    });
    let start = Instant::now();
    let result = (|| {
        let mut stdout = None;
        let mut status = None;
        loop {
            if stdout.is_none() {
                match receiver.try_recv() {
                    Ok(bytes) => stdout = Some(bytes?),
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        return Err(std::io::Error::other("command output reader failed"));
                    }
                }
            }
            if status.is_none() {
                status = child.try_wait()?;
            }
            if let (Some(stdout), Some(status)) = (stdout.as_mut(), status) {
                return Ok(Output {
                    status,
                    stdout: std::mem::take(stdout),
                    stderr: Vec::new(),
                });
            }
            if start.elapsed() >= timeout {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("command timed out after {}s", timeout.as_secs()),
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

pub trait CommandTimeoutExt {
    fn output_timed(&mut self, timeout: Duration) -> std::io::Result<Output>;
}

impl CommandTimeoutExt for Command {
    fn output_timed(&mut self, timeout: Duration) -> std::io::Result<Output> {
        run_with_timeout(self, timeout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_stdout_accepts_the_limit_and_rejects_overflow() {
        let output = run_with_bounded_stdout(
            Command::new("sh").args(["-c", "head -c 200000 /dev/zero"]),
            GH_TIMEOUT,
            200_000,
        )
        .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout.len(), 200_000);
        let start = Instant::now();
        let error = run_with_bounded_stdout(
            Command::new("sh").args(["-c", "exec cat /dev/zero"]),
            GH_TIMEOUT,
            200_000,
        )
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn bounded_stdout_times_out_during_read_and_after_stdout_closes() {
        for script in ["exec sleep 30", "exec 1>&-; exec sleep 30"] {
            let start = Instant::now();
            let error = run_with_bounded_stdout(
                Command::new("sh").args(["-c", script]),
                Duration::from_millis(100),
                1024,
            )
            .unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
            assert!(start.elapsed() < Duration::from_secs(2));
        }
    }

    #[test]
    fn bounded_stdout_times_out_if_descendant_keeps_the_pipe_open() {
        let start = Instant::now();
        let error = run_with_bounded_stdout(
            Command::new("sh").args(["-c", "sleep 1 & exit 0"]),
            Duration::from_millis(100),
            1024,
        )
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_millis(800));
    }

    #[test]
    fn a_descendant_holding_the_pipes_does_not_hold_the_caller() {
        let start = Instant::now();
        let out = run_with_timeout(
            Command::new("sh").args(["-c", "echo done; sleep 5 & exit 0"]),
            GH_TIMEOUT,
        )
        .expect("the command exited");
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "done");
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn returns_output_of_a_successful_command() {
        let mut cmd = Command::new("echo");
        cmd.arg("hello");
        let out = run_with_timeout(&mut cmd, GH_TIMEOUT).expect("ran");
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hello");
    }

    #[test]
    fn kills_a_command_that_outlives_its_timeout() {
        let start = Instant::now();
        let mut cmd = Command::new("sleep");
        cmd.arg("30");
        let err = run_with_timeout(&mut cmd, Duration::from_millis(150))
            .expect_err("a 30s sleep must not outlive a 150ms budget");
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "the call must return promptly, took {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn reports_a_nonzero_exit_rather_than_erroring() {
        let mut cmd = Command::new("false");
        let out = run_with_timeout(&mut cmd, GH_TIMEOUT).expect("ran");
        assert!(!out.status.success());
    }

    #[test]
    fn the_extension_trait_bounds_a_builder_chain() {
        let start = Instant::now();
        let err = Command::new("sleep")
            .arg("30")
            .output_timed(Duration::from_millis(150))
            .expect_err("must not outlive the budget");
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn returns_output_larger_than_the_pipe_buffer() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "head -c 200000 /dev/zero"]);
        let out = run_with_timeout(&mut cmd, GH_TIMEOUT)
            .expect("a 200 KB result is not a stalled command");
        assert_eq!(out.stdout.len(), 200_000);
    }

    #[test]
    fn input_larger_than_the_pipe_buffer_is_echoed_back() {
        let input = vec![b'x'; 400_000];
        let out = run_with_input(&mut Command::new("cat"), input.clone(), GH_TIMEOUT).unwrap();
        assert!(out.stdout == input, "{} bytes", out.stdout.len());
    }

    #[test]
    fn a_child_that_never_reads_its_input_still_times_out() {
        let start = Instant::now();
        let error = run_with_input(
            Command::new("sleep").arg("30"),
            vec![b'x'; 400_000],
            Duration::from_millis(150),
        )
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn sets_the_prompt_guards() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "echo $GH_PROMPT_DISABLED$GIT_TERMINAL_PROMPT"]);
        let out = run_with_timeout(&mut cmd, GH_TIMEOUT).expect("ran");
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "10");
    }
}
