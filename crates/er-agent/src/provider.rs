use std::fmt;
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use crate::agent_run::AgentRunHandle;
use crate::argv::CliFamily;
use crate::decode::OutputProtocol;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub protocol: OutputProtocol,
    pub timeout: Duration,
    strip_github_token: bool,
    prompt_on_stdin: bool,
    input: Option<String>,
}

pub use er_core::pr_bot::GITHUB_TOKEN_VARS;

impl ProviderSpec {
    pub fn new(
        program: impl Into<String>,
        args: Vec<String>,
        protocol: OutputProtocol,
        timeout: Duration,
    ) -> Self {
        let program = program.into();
        Self {
            prompt_on_stdin: CliFamily::detect(&program).reads_prompt_from_stdin(),
            input: None,
            program,
            args,
            env: Vec::new(),
            protocol,
            timeout,
            strip_github_token: true,
        }
    }

    #[must_use]
    pub fn with_env(mut self, env: Vec<(String, String)>) -> Self {
        debug_assert!(
            !self.strip_github_token
                || env
                    .iter()
                    .all(|(name, _)| !GITHUB_TOKEN_VARS.contains(&name.as_str())),
            "a stripping spec drops a GitHub token set in its env; opt out first"
        );
        self.env = env;
        self
    }

    #[must_use]
    pub const fn for_family(mut self, family: CliFamily) -> Self {
        self.prompt_on_stdin = family.reads_prompt_from_stdin();
        self
    }

    // ADR 0144
    #[must_use]
    pub fn with_prompt(mut self, prompt: &str) -> Self {
        if prompt.is_empty() {
            self.args = substituted_args(&self.args, prompt);
            return self;
        }
        let mut slots = self
            .args
            .iter()
            .enumerate()
            .filter(|(_, arg)| arg.contains(PROMPT_SLOT));
        let slot = slots.next().map(|(at, arg)| (at, arg.clone()));
        let movable = slots.next().is_none()
            && slot
                .as_ref()
                .is_none_or(|(at, arg)| arg == PROMPT_SLOT || self.is_free_text(*at));
        if !self.prompt_on_stdin || !movable {
            self.args = substituted_args(&self.args, prompt);
            return self;
        }
        self.input = Some(match slot {
            Some((at, arg)) => {
                self.args.remove(at);
                arg.replace(PROMPT_SLOT, prompt)
            }
            None => prompt.to_string(),
        });
        self
    }

    fn is_free_text(&self, at: usize) -> bool {
        let before = at.checked_sub(1).and_then(|at| self.args.get(at));
        let after_a_flag = before
            .is_some_and(|arg| arg.starts_with('-') && !["-p", "--print"].contains(&arg.as_str()));
        !after_a_flag && self.args.get(at).is_some_and(|arg| !arg.starts_with('-'))
    }

    pub fn input(&self) -> Option<&str> {
        self.input.as_deref()
    }

    #[must_use]
    pub fn inheriting_github_token(mut self) -> Self {
        self.strip_github_token = false;
        self
    }

    pub const fn strips_github_token(&self) -> bool {
        self.strip_github_token
    }
}

const PROMPT_SLOT: &str = "{prompt}";

fn substituted_args(args: &[String], prompt: &str) -> Vec<String> {
    let has_placeholder = args.iter().any(|arg| arg.contains(PROMPT_SLOT));
    let mut out: Vec<String> = args
        .iter()
        .map(|arg| arg.replace(PROMPT_SLOT, prompt))
        .collect();
    if !has_placeholder && !prompt.is_empty() {
        out.push(prompt.to_string());
    }
    out
}

#[derive(Debug)]
pub struct ProviderOutput {
    pub stdout: String,
    pub stderr: String,
    pub status: std::process::ExitStatus,
}

#[derive(Debug)]
pub enum ProviderError {
    Spawn(anyhow::Error),
    TimedOut(Duration),
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(error) => write!(f, "failed to spawn: {error}"),
            Self::TimedOut(limit) => write!(f, "timed out after {limit:?}"),
        }
    }
}

impl std::error::Error for ProviderError {}

pub fn spawn(
    spec: &ProviderSpec,
    work_dir: &str,
) -> Result<(Arc<AgentRunHandle>, Child), ProviderError> {
    let run = AgentRunHandle::new();
    let child = spawn_with(Arc::clone(&run), spec, work_dir)?;
    Ok((run, child))
}

pub fn spawn_with(
    run: Arc<AgentRunHandle>,
    spec: &ProviderSpec,
    work_dir: &str,
) -> Result<Child, ProviderError> {
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .current_dir(work_dir)
        .stdin(if spec.input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in &spec.env {
        cmd.env(key, value);
    }
    if spec.strip_github_token {
        for name in GITHUB_TOKEN_VARS {
            cmd.env_remove(name);
        }
    }
    let mut child = run.spawn(&mut cmd).map_err(ProviderError::Spawn)?;
    if let (Some(mut pipe), Some(input)) = (child.stdin.take(), spec.input.clone()) {
        std::thread::spawn(move || {
            let _ = pipe.write_all(input.as_bytes());
        });
    }
    run.arm_timeout(spec.timeout);
    Ok(child)
}

pub fn run(spec: &ProviderSpec, work_dir: &str) -> Result<ProviderOutput, ProviderError> {
    let (run, child) = spawn(spec, work_dir)?;
    let output = run
        .wait_for_output(child)
        .map_err(|error| ProviderError::Spawn(error.into()))?;
    if run.is_timed_out() {
        return Err(ProviderError::TimedOut(spec.timeout));
    }
    Ok(ProviderOutput {
        stdout: String::from_utf8_lossy(&output.stdout).to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        status: output.status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(program: &str, args: &[&str]) -> ProviderSpec {
        ProviderSpec::new(
            program,
            args.iter().map(ToString::to_string).collect(),
            OutputProtocol::Plain,
            Duration::from_secs(10),
        )
    }

    #[test]
    fn prompt_substitution_replaces_a_placeholder_or_appends() {
        let replaced = substituted_args(&["run".into(), "{prompt}".into()], "hello");
        assert_eq!(replaced, ["run", "hello"]);
        let appended = substituted_args(&["run".into()], "hello");
        assert_eq!(appended, ["run", "hello"]);
        let empty = substituted_args(&["run".into()], "");
        assert_eq!(empty, ["run"]);
    }

    #[test]
    fn a_known_cli_gets_its_prompt_on_stdin_and_none_of_it_in_its_arguments() {
        for (program, args, left) in [
            (
                "claude",
                &["--print", "-p", "{prompt}", "--verbose"][..],
                &["--print", "-p", "--verbose"][..],
            ),
            ("codex", &["exec", "{prompt}"], &["exec"]),
            ("/opt/bin/opencode", &["run", "{prompt}"], &["run"]),
            ("claude", &["--print"], &["--print"]),
        ] {
            let given = spec(program, args).with_prompt("secret");
            assert_eq!(given.args, left, "{program}");
            assert_eq!(given.input(), Some("secret"), "{program}");
        }
        let worded = spec("claude", &["--print", "Do this: {prompt}"]).with_prompt("secret");
        assert_eq!(worded.args, ["--print"]);
        assert_eq!(worded.input(), Some("Do this: secret"));
    }

    #[test]
    fn a_cli_not_known_to_read_stdin_keeps_its_prompt_argument() {
        for program in ["agent", "my-tool"] {
            let given = spec(program, &["-p", "{prompt}"]).with_prompt("hello");
            assert_eq!(given.args, ["-p", "hello"], "{program}");
            assert_eq!(given.input(), None, "{program}");
        }
    }

    #[test]
    fn a_prompt_inside_a_flags_value_stays_where_the_user_put_it() {
        for (program, args, given_args) in [
            (
                "claude",
                &["--print", "--task={prompt}"][..],
                &["--print", "--task=hello"][..],
            ),
            (
                "codex",
                &["exec", "-c", "note={prompt}"],
                &["exec", "-c", "note=hello"],
            ),
            (
                "claude",
                &["-c", "claude -p '{prompt}'"],
                &["-c", "claude -p 'hello'"],
            ),
        ] {
            let given = spec(program, args).with_prompt("hello");
            assert_eq!(given.args, given_args);
            assert_eq!(given.input(), None);
        }
        let after_a_switch = spec("codex", &["exec", "--json", "{prompt}"]).with_prompt("hello");
        assert_eq!(after_a_switch.args, ["exec", "--json"]);
        assert_eq!(after_a_switch.input(), Some("hello"));
    }

    #[test]
    fn a_configured_family_decides_for_a_wrapper_command() {
        let wrapped = spec("my-claude", &["-p", "{prompt}"])
            .for_family(CliFamily::Claude)
            .with_prompt("secret");
        assert_eq!(wrapped.args, ["-p"]);
        assert_eq!(wrapped.input(), Some("secret"));
    }

    #[cfg(unix)]
    #[test]
    fn a_prompt_larger_than_the_pipe_reaches_a_child_that_writes_before_it_reads() {
        let prompt = "x".repeat(3 * 1024 * 1024);
        let script = "head -c 300000 /dev/zero | tr '\\0' y; wc -c";
        let given = spec("sh", &["-c", script])
            .for_family(CliFamily::Claude)
            .with_prompt(&prompt);
        let output = run(&given, "/").expect("the child runs");
        assert!(output.status.success());
        let count = output.stdout.trim_start_matches('y').trim();
        assert_eq!(count, prompt.len().to_string());
    }

    #[cfg(unix)]
    #[test]
    fn a_child_that_never_reads_its_prompt_still_ends_the_run() {
        let given = spec("sh", &["-c", "echo done"])
            .for_family(CliFamily::Claude)
            .with_prompt(&"x".repeat(1024 * 1024));
        let output = run(&given, "/").expect("the child runs");
        assert_eq!(output.stdout, "done\n");
    }
}
