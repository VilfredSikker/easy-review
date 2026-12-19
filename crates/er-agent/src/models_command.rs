use crate::decode::OutputProtocol;
use crate::provider::{self, ProviderError, ProviderSpec};
use anyhow::{bail, Context, Result};
use std::time::Duration;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);

pub fn run_models_command(cmd: &[String]) -> Result<String> {
    if cmd.is_empty() || cmd[0].trim().is_empty() {
        bail!("models_command is empty");
    }
    let spec = ProviderSpec {
        program: cmd[0].clone(),
        args: cmd[1..].to_vec(),
        env: vec![
            ("GH_PROMPT_DISABLED".into(), "1".into()),
            ("GH_NO_UPDATE_NOTIFIER".into(), "1".into()),
            ("GIT_TERMINAL_PROMPT".into(), "0".into()),
        ],
        protocol: OutputProtocol::Plain,
        timeout: COMMAND_TIMEOUT,
        strip_github_token: false,
    };
    let work_dir = std::env::current_dir().context("resolve the working directory")?;
    let output =
        provider::run(&spec, &work_dir.to_string_lossy()).map_err(|error| match error {
            ProviderError::TimedOut(limit) => {
                anyhow::anyhow!("models_command timed out after {limit:?}")
            }
            ProviderError::Spawn(error) => {
                anyhow::anyhow!("failed to run models_command {}: {error}", spec.program)
            }
        })?;

    if !output.status.success() {
        let snippet: String = output.stderr.chars().take(200).collect();
        bail!(
            "models_command exited with {}: {}",
            output.status,
            snippet.trim()
        );
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_takes_no_slot() {
        let _serial = crate::agent_slots::test_serial();
        let held = crate::agent_slots::acquire_blocking_for_test(
            crate::agent_slots::Workload::Background,
            1,
            1,
        );
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = run_models_command(&["sh".into(), "-c".into(), "printf model-1".into()]);
            let _ = tx.send(result);
        });

        let result = rx
            .recv_timeout(Duration::from_secs(2))
            .expect("discovery must not wait on the agent slot");
        assert_eq!(result.unwrap(), "model-1");
        drop(held);
    }

    #[test]
    fn returns_output_larger_than_the_pipe_buffer() {
        let cmd = vec![
            "sh".to_string(),
            "-c".to_string(),
            "head -c 200000 /dev/zero".to_string(),
        ];
        let stdout = run_models_command(&cmd).expect("a 200 KB listing is not a hung command");
        assert_eq!(stdout.len(), 200_000);
    }
}
