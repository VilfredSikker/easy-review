use std::fmt;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use crate::agent_run::AgentRunHandle;
use crate::decode::OutputProtocol;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub protocol: OutputProtocol,
    pub timeout: Duration,
    strip_github_token: bool,
}

pub const GITHUB_TOKEN_VARS: [&str; 6] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "ACTIONS_RUNTIME_TOKEN",
    "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
];

impl ProviderSpec {
    pub fn new(
        program: impl Into<String>,
        args: Vec<String>,
        protocol: OutputProtocol,
        timeout: Duration,
    ) -> Self {
        Self {
            program: program.into(),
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
    pub fn inheriting_github_token(mut self) -> Self {
        self.strip_github_token = false;
        self
    }

    pub const fn strips_github_token(&self) -> bool {
        self.strip_github_token
    }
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
        .stdin(Stdio::null())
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
    let child = run.spawn(&mut cmd).map_err(ProviderError::Spawn)?;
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
