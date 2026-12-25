use super::*;

#[cfg(unix)]
fn fake(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
fn path_of(dirs: &[&Path]) -> OsString {
    let mut all: Vec<PathBuf> = dirs.iter().map(|dir| dir.to_path_buf()).collect();
    all.extend([PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
    std::env::join_paths(all).unwrap()
}

fn limits() -> ScriptLimits {
    ScriptLimits {
        timeout: Duration::from_secs(10),
        max_output: 1 << 20,
    }
}

#[test]
fn a_script_is_installed_once_under_its_sha() {
    let base = tempfile::tempdir().unwrap();
    let home = install_script(base.path(), "tool.mjs", b"console.log(1)").unwrap();
    assert_eq!(home.sha, script_sha(b"console.log(1)"));
    assert!(home.dir.starts_with(base.path()));
    assert_eq!(std::fs::read(&home.script).unwrap(), b"console.log(1)");
    assert_eq!(std::fs::read(&home.empty_config).unwrap(), b"");
    std::fs::write(&home.script, "tampered").unwrap();
    let again = install_script(base.path(), "tool.mjs", b"console.log(1)").unwrap();
    assert_eq!(again, home);
    assert_eq!(std::fs::read(&home.script).unwrap(), b"console.log(1)");
    let other = install_script(base.path(), "tool.mjs", b"console.log(2)").unwrap();
    assert_ne!(other.dir, home.dir);
}

#[test]
fn node_versions_read_their_major() {
    assert_eq!(node_major("v22.23.5\n"), Some(22));
    assert_eq!(node_major("v16.0.0"), Some(16));
    assert_eq!(node_major("nonsense"), None);
}

#[cfg(unix)]
#[test]
fn node_18_or_later_is_found_before_bun() {
    let dir = tempfile::tempdir().unwrap();
    let node = fake(dir.path(), "node", "echo v20.1.0");
    fake(dir.path(), "bun", "echo 1.2.0");
    let found = find_runtime(&path_of(&[dir.path()])).unwrap();
    assert_eq!(found.kind, RuntimeKind::Node);
    assert_eq!(found.program, node);
    assert_eq!(found.version, "v20.1.0");
}

#[cfg(unix)]
#[test]
fn an_old_node_falls_back_to_bun() {
    let dir = tempfile::tempdir().unwrap();
    fake(dir.path(), "node", "echo v16.20.0");
    let bun = fake(dir.path(), "bun", "echo 1.2.0");
    let found = find_runtime(&path_of(&[dir.path()])).unwrap();
    assert_eq!(found.kind, RuntimeKind::Bun);
    assert_eq!(found.program, bun);
}

#[cfg(unix)]
#[test]
fn no_runtime_on_the_path_is_none() {
    let dir = tempfile::tempdir().unwrap();
    fake(dir.path(), "node", "exit 3");
    let path = std::env::join_paths([dir.path()]).unwrap();
    assert_eq!(find_runtime(&path), None);
}

#[cfg(unix)]
fn runtime(kind: RuntimeKind, program: PathBuf) -> ScriptRuntime {
    ScriptRuntime {
        kind,
        program,
        version: "v20.1.0".to_string(),
    }
}

#[cfg(unix)]
#[test]
fn the_child_gets_only_path_home_and_lang_and_runs_in_the_script_folder() {
    let bin = tempfile::tempdir().unwrap();
    let base = tempfile::tempdir().unwrap();
    let node = fake(bin.path(), "node", "pwd; env | sort; echo \"args $*\"");
    let home = install_script(base.path(), "tool.mjs", b"").unwrap();
    let path = path_of(&[bin.path()]);
    let out = run_script(
        &runtime(RuntimeKind::Node, node),
        &home,
        &[OsString::from("/repo")],
        &path,
        limits(),
    )
    .unwrap();
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_eq!(
        std::fs::canonicalize(lines[0]).unwrap(),
        std::fs::canonicalize(&home.dir).unwrap()
    );
    let names: Vec<&str> = lines[1..lines.len() - 1]
        .iter()
        .filter_map(|line| line.split_once('=').map(|(name, _)| name))
        .filter(|name| !["PWD", "SHLVL", "_", "OLDPWD"].contains(name))
        .collect();
    assert!(
        names.iter().all(|name| KEPT_ENV.contains(name)),
        "{names:?}"
    );
    assert!(names.contains(&"PATH"));
    assert_eq!(
        *lines.last().unwrap(),
        format!("args {} /repo", home.script.display())
    );
}

#[cfg(unix)]
#[test]
fn bun_is_told_to_skip_env_files_and_read_an_empty_config() {
    let bin = tempfile::tempdir().unwrap();
    let base = tempfile::tempdir().unwrap();
    let bun = fake(bin.path(), "bun", "echo \"$*\"");
    let home = install_script(base.path(), "tool.mjs", b"").unwrap();
    let out = run_script(
        &runtime(RuntimeKind::Bun, bun),
        &home,
        &[OsString::from("/repo")],
        &path_of(&[bin.path()]),
        limits(),
    )
    .unwrap();
    assert_eq!(
        out.stdout.trim(),
        format!(
            "--no-env-file --config={} {} /repo",
            home.empty_config.display(),
            home.script.display()
        )
    );
}

#[cfg(unix)]
#[test]
fn a_script_past_its_timeout_is_stopped() {
    let bin = tempfile::tempdir().unwrap();
    let base = tempfile::tempdir().unwrap();
    let node = fake(bin.path(), "node", "sleep 30");
    let home = install_script(base.path(), "tool.mjs", b"").unwrap();
    let started = std::time::Instant::now();
    let error = run_script(
        &runtime(RuntimeKind::Node, node),
        &home,
        &[],
        &path_of(&[bin.path()]),
        ScriptLimits {
            timeout: Duration::from_millis(300),
            max_output: 1024,
        },
    )
    .unwrap_err();
    assert!(matches!(error, ScriptError::TimedOut(_)), "{error}");
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[cfg(unix)]
#[test]
fn a_script_that_prints_past_the_cap_is_stopped() {
    let bin = tempfile::tempdir().unwrap();
    let base = tempfile::tempdir().unwrap();
    let node = fake(bin.path(), "node", "yes ledger");
    let home = install_script(base.path(), "tool.mjs", b"").unwrap();
    let error = run_script(
        &runtime(RuntimeKind::Node, node),
        &home,
        &[],
        &path_of(&[bin.path()]),
        ScriptLimits {
            timeout: Duration::from_secs(20),
            max_output: 4096,
        },
    )
    .unwrap_err();
    assert!(
        matches!(error, ScriptError::OutputTooLarge { limit: 4096 }),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn a_failed_script_reports_its_stderr() {
    let bin = tempfile::tempdir().unwrap();
    let base = tempfile::tempdir().unwrap();
    let node = fake(bin.path(), "node", "echo broken >&2; exit 4");
    let home = install_script(base.path(), "tool.mjs", b"").unwrap();
    let error = run_script(
        &runtime(RuntimeKind::Node, node),
        &home,
        &[],
        &path_of(&[bin.path()]),
        limits(),
    )
    .unwrap_err();
    match error {
        ScriptError::Failed { code, stderr } => {
            assert_eq!(code, Some(4));
            assert_eq!(stderr.trim(), "broken");
        }
        other => panic!("{other}"),
    }
}

#[test]
fn a_run_folder_reads_its_output_under_a_cap_and_is_removed() {
    let base = tempfile::tempdir().unwrap();
    let home = install_script(base.path(), "tool.mjs", b"").unwrap();
    let run = RunDir::new(&home).unwrap();
    let path = run.path().to_path_buf();
    std::fs::write(path.join("out.json"), "x".repeat(100)).unwrap();
    assert_eq!(run.read_capped("out.json", 100).unwrap().len(), 100);
    assert!(matches!(
        run.read_capped("out.json", 99),
        Err(ScriptError::OutputTooLarge { limit: 99 })
    ));
    assert!(matches!(
        run.read_capped("missing.json", 100),
        Err(ScriptError::NoOutput(_))
    ));
    drop(run);
    assert!(!path.exists());
}
