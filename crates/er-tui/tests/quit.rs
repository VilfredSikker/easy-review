#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn git(repo: &Path, args: &[&str]) {
    let ran = Command::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(repo)
        .status();
    assert!(ran.is_ok_and(|status| status.success()), "git {args:?}");
}

fn ps(field: &str, pid: &str) -> String {
    let out = Command::new("ps")
        .args(["-ww", "-o", field, "-p", pid])
        .output()
        .map(|out| out.stdout)
        .unwrap_or_default();
    String::from_utf8_lossy(&out).trim().to_string()
}

fn alive(pid: &str) -> bool {
    let stat = ps("stat=", pid);
    !stat.is_empty() && !stat.starts_with('Z')
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_stopped_er_takes_its_agent_along_and_never_showed_the_prompt_in_a_process_listing() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("widgets");
    let storage = dir.path().join("storage");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&storage).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("CLAUDE.md"), "the private rule\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "base"]);
    git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/acme/widgets.git",
        ],
    );

    let agent = dir.path().join("claude");
    let (pid_file, prompt_file) = (dir.path().join("pid"), dir.path().join("prompt"));
    std::fs::write(
        &agent,
        format!(
            "#!/bin/sh\ncat > '{}'\necho $$ > '{}'\nsleep 300\n",
            prompt_file.display(),
            pid_file.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(
        storage.join("agents.toml"),
        format!(
            "[ai_hub]\ndefault_provider = \"fake\"\ndefault_model = \"m\"\n\n[ai_hub.providers.fake]\ncommand = \"{}\"\nargs = [\"--print\", \"-p\", \"{{prompt}}\"]\n\n[[ai_hub.providers.fake.models]]\nid = \"m\"\n",
            agent.display()
        ),
    )
    .unwrap();

    let log = dir.path().join("log");
    let mut er = Command::new(env!("CARGO_BIN_EXE_er"))
        .args(["setup", "--yes"])
        .current_dir(&repo)
        .env("ER_STORAGE_ROOT", &storage)
        .env("HOME", dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&log).unwrap())
        .spawn()
        .unwrap();
    wait_for("the agent never started", || {
        if let Some(status) = er.try_wait().unwrap() {
            let log = std::fs::read_to_string(&log).unwrap_or_default();
            panic!("er ended early ({status}): {log}");
        }
        std::fs::read_to_string(&pid_file).is_ok_and(|pid| pid.ends_with('\n'))
    });
    let pid = std::fs::read_to_string(&pid_file).unwrap();
    let pid = pid.trim();

    let prompt = std::fs::read_to_string(&prompt_file).unwrap();
    let line = prompt.lines().find(|line| line.len() > 40).unwrap();
    let listed = ps("args=", pid);
    assert!(listed.contains("--print"), "{listed}");
    assert!(!listed.contains(line), "{listed}");

    let term = Command::new("/bin/kill")
        .args(["-s", "TERM", &er.id().to_string()])
        .status()
        .unwrap();
    assert!(term.success());
    let mut ended = None;
    wait_for("er outlived SIGTERM", || {
        ended = er.try_wait().unwrap();
        ended.is_some()
    });
    assert_eq!(
        std::os::unix::process::ExitStatusExt::signal(&ended.unwrap()),
        Some(15)
    );
    wait_for("the agent outlived er", || !alive(pid));
}
