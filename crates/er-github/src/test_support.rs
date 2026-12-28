use std::process::{ExitStatus, Output};
use std::sync::Mutex;

use crate::runner::{GhCall, GhRunner};
use crate::testing::ScriptedRunner;

#[derive(Default)]
pub struct InputRunner {
    scripted: ScriptedRunner,
    inputs: Mutex<Vec<String>>,
}

impl InputRunner {
    pub fn inputs(&self) -> Vec<String> {
        self.inputs.lock().unwrap().clone()
    }
}

impl std::ops::Deref for InputRunner {
    type Target = ScriptedRunner;

    fn deref(&self) -> &ScriptedRunner {
        &self.scripted
    }
}

impl GhRunner for InputRunner {
    fn run(&self, call: &GhCall<'_>) -> std::io::Result<Output> {
        let flag = call.args.iter().position(|arg| arg == "--input");
        if let Some(path) = flag.and_then(|flag| call.args.get(flag + 1)) {
            let sent = std::fs::read_to_string(path)?;
            self.inputs.lock().unwrap().push(sent);
        }
        self.scripted.run(call)
    }

    fn spawn_detached(&self, args: &[String], dir: Option<&str>) -> std::io::Result<()> {
        self.scripted.spawn_detached(args, dir)
    }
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

pub fn output(exit: i32, stdout: impl Into<Vec<u8>>, stderr: impl Into<Vec<u8>>) -> Output {
    Output {
        status: exit_status(exit),
        stdout: stdout.into(),
        stderr: stderr.into(),
    }
}
