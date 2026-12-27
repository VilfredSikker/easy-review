use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::agent_run::AgentRunHandle;
use crate::env_path::find_on_path_in;

pub const MIN_NODE_MAJOR: u32 = 18;
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const PROBE_OUTPUT: u64 = 4096;
const KEPT_ENV: [&str; 3] = ["PATH", "HOME", "LANG"];
const EMPTY_CONFIG: &str = "empty-bunfig.toml";

static RUN_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeKind {
    Node,
    Bun,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptRuntime {
    pub kind: RuntimeKind,
    pub program: PathBuf,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptHome {
    pub dir: PathBuf,
    pub script: PathBuf,
    pub sha: String,
    empty_config: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptLimits {
    pub timeout: Duration,
    pub max_output: u64,
}

#[derive(Debug)]
pub struct ScriptOutput {
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug)]
pub enum ScriptError {
    Spawn(String),
    TimedOut(Duration),
    Failed { code: Option<i32>, stderr: String },
    OutputTooLarge { limit: u64 },
    NoOutput(String),
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(error) => write!(f, "the script could not start: {error}"),
            Self::TimedOut(limit) => write!(
                f,
                "the script ran past {}s and was stopped",
                limit.as_secs()
            ),
            Self::Failed { code, stderr } => {
                let code =
                    code.map_or_else(|| "a signal".to_string(), |code| format!("code {code}"));
                let said: String = stderr.trim().chars().take(400).collect();
                write!(f, "the script stopped with {code}: {said}")
            }
            Self::OutputTooLarge { limit } => {
                write!(
                    f,
                    "the script wrote more than {limit} bytes, so its output was dropped"
                )
            }
            Self::NoOutput(error) => write!(f, "the script left no output: {error}"),
        }
    }
}

impl std::error::Error for ScriptError {}

pub fn script_sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn install_script(base: &Path, name: &str, bytes: &[u8]) -> std::io::Result<ScriptHome> {
    let sha = script_sha(bytes);
    let dir = base.join(sha.get(..16).unwrap_or(&sha));
    std::fs::create_dir_all(&dir)?;
    let script = dir.join(name);
    if std::fs::read(&script).ok().as_deref() != Some(bytes) {
        write_atomic(&script, bytes)?;
    }
    let empty_config = dir.join(EMPTY_CONFIG);
    if std::fs::metadata(&empty_config).map_or(true, |meta| meta.len() != 0) {
        write_atomic(&empty_config, b"")?;
    }
    Ok(ScriptHome {
        dir,
        script,
        sha,
        empty_config,
    })
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(
        ".tmp.{}.{}",
        std::process::id(),
        RUN_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let staged = path.with_file_name(name);
    std::fs::write(&staged, bytes)?;
    std::fs::rename(&staged, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&staged);
    })
}

pub struct RunDir {
    path: PathBuf,
}

impl RunDir {
    pub fn new(home: &ScriptHome) -> std::io::Result<Self> {
        let path = home.dir.join("runs").join(format!(
            "{}-{}",
            std::process::id(),
            RUN_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn write(&self, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
        let path = self.path.join(name);
        write_atomic(&path, bytes)?;
        Ok(path)
    }

    pub fn read_capped(&self, name: &str, limit: u64) -> Result<String, ScriptError> {
        let path = self.path.join(name);
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|error| ScriptError::NoOutput(error.to_string()))?;
        if !meta.is_file() {
            return Err(ScriptError::NoOutput("not a regular file".to_string()));
        }
        if meta.len() > limit {
            return Err(ScriptError::OutputTooLarge { limit });
        }
        let mut text = String::new();
        std::fs::File::open(&path)
            .and_then(|file| file.take(limit + 1).read_to_string(&mut text))
            .map_err(|error| ScriptError::NoOutput(error.to_string()))?;
        if text.len() as u64 > limit {
            return Err(ScriptError::OutputTooLarge { limit });
        }
        Ok(text)
    }
}

impl Drop for RunDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

pub fn find_runtime(path_env: &OsStr) -> Option<ScriptRuntime> {
    let node = find_on_path_in("node", path_env).and_then(|program| {
        let version = probe(&program, path_env)?;
        (node_major(&version)? >= MIN_NODE_MAJOR).then_some(ScriptRuntime {
            kind: RuntimeKind::Node,
            program,
            version,
        })
    });
    node.or_else(|| {
        let program = find_on_path_in("bun", path_env)?;
        let version = probe(&program, path_env)?;
        Some(ScriptRuntime {
            kind: RuntimeKind::Bun,
            program,
            version,
        })
    })
}

fn node_major(version: &str) -> Option<u32> {
    version
        .trim()
        .trim_start_matches('v')
        .split('.')
        .next()?
        .parse()
        .ok()
}

fn probe(program: &Path, path_env: &OsStr) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.arg("--version");
    let limits = ScriptLimits {
        timeout: PROBE_TIMEOUT,
        max_output: PROBE_OUTPUT,
    };
    let cwd = std::env::temp_dir();
    let output = run_hardened(cmd, &cwd, path_env, limits).ok()?;
    let version = output.stdout.trim().to_string();
    (!version.is_empty() && !version.contains(char::is_whitespace)).then_some(version)
}

// ADR 0158
pub fn run_script(
    runtime: &ScriptRuntime,
    home: &ScriptHome,
    args: &[OsString],
    path_env: &OsStr,
    limits: ScriptLimits,
) -> Result<ScriptOutput, ScriptError> {
    let mut cmd = Command::new(&runtime.program);
    if runtime.kind == RuntimeKind::Bun {
        let mut config = OsString::from("--config=");
        config.push(&home.empty_config);
        cmd.arg("--no-env-file").arg(config);
    }
    cmd.arg(&home.script).args(args);
    run_hardened(cmd, &home.dir, path_env, limits)
}

fn run_hardened(
    mut cmd: Command,
    cwd: &Path,
    path_env: &OsStr,
    limits: ScriptLimits,
) -> Result<ScriptOutput, ScriptError> {
    cmd.current_dir(cwd)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in KEPT_ENV {
        let value = if name == "PATH" {
            Some(path_env.to_os_string())
        } else {
            std::env::var_os(name)
        };
        if let Some(value) = value {
            cmd.env(name, value);
        }
    }
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SYSTEMROOT") {
        cmd.env("SYSTEMROOT", root);
    }
    let run = AgentRunHandle::new();
    let mut child = run
        .spawn(&mut cmd)
        .map_err(|error| ScriptError::Spawn(error.to_string()))?;
    run.arm_timeout(limits.timeout);
    let stdout = child
        .stdout
        .take()
        .map(|pipe| drain(pipe, limits.max_output, Arc::clone(&run)));
    let stderr = child
        .stderr
        .take()
        .map(|pipe| drain(pipe, limits.max_output, Arc::clone(&run)));
    let status = run
        .wait_for(child)
        .map_err(|error| ScriptError::Spawn(error.to_string()))?;
    let (stdout, out_over) = stdout.map_or((Vec::new(), false), join);
    let (stderr, _) = stderr.map_or((Vec::new(), false), join);
    if run.is_timed_out() {
        return Err(ScriptError::TimedOut(limits.timeout));
    }
    if out_over {
        return Err(ScriptError::OutputTooLarge {
            limit: limits.max_output,
        });
    }
    let stderr = String::from_utf8_lossy(&stderr).into_owned();
    if !status.success() {
        return Err(ScriptError::Failed {
            code: status.code(),
            stderr,
        });
    }
    Ok(ScriptOutput {
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr,
    })
}

type Drained = std::thread::JoinHandle<(Vec<u8>, bool)>;

fn drain(mut pipe: impl Read + Send + 'static, limit: u64, run: Arc<AgentRunHandle>) -> Drained {
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut over = false;
        let mut chunk = [0_u8; 8192];
        while let Ok(read) = pipe.read(&mut chunk) {
            if read == 0 {
                break;
            }
            let room = usize::try_from(limit)
                .unwrap_or(usize::MAX)
                .saturating_sub(kept.len());
            if read > room && !over {
                over = true;
                run.kill();
            }
            kept.extend_from_slice(chunk.get(..read.min(room)).unwrap_or_default());
        }
        (kept, over)
    })
}

fn join(handle: Drained) -> (Vec<u8>, bool) {
    handle.join().unwrap_or_default()
}

#[cfg(test)]
mod tests;
