use er_core::diff::{parse_diff, DiffFile};
use er_git::{CliGit, Git};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

fn repo(files: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let root = dir.path();
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "user.email", "t@example.invalid"]);
    git(root, &["config", "user.name", "Tests"]);
    for file in files {
        std::fs::write(root.join(file), "one\n").unwrap_or_else(|e| panic!("{e}"));
    }
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "--allow-empty", "-m", "base"]);
    dir
}

fn paths(raw: &str) -> Vec<String> {
    parse_diff(raw).into_iter().map(|f| f.path).collect()
}

fn unstaged(root: &str) -> Vec<DiffFile> {
    parse_diff(
        &CliGit
            .diff_raw("unstaged", "main", root, None)
            .unwrap_or_else(|e| panic!("{e}")),
    )
}

#[test]
fn every_diff_names_a_non_ascii_file_under_any_prefix_config() {
    const NAME: &str = "é.txt";
    for config in [None, Some("diff.noprefix"), Some("diff.mnemonicPrefix")] {
        let dir = repo(&[NAME]);
        let root_path = dir.path();
        let root = root_path.to_str().unwrap();
        if let Some(key) = config {
            git(root_path, &["config", key, "true"]);
        }
        let want = vec![NAME.to_string()];

        git(root_path, &["checkout", "-q", "-b", "feature"]);
        std::fs::write(root_path.join(NAME), "two\n").unwrap();
        let raw = CliGit.diff_raw("unstaged", "main", root, None).unwrap();
        assert_eq!(paths(&raw), want, "{config:?} {raw}");
        let raw = CliGit
            .diff_raw_file("unstaged", "main", root, NAME, None, None)
            .unwrap();
        assert_eq!(paths(&raw), want, "{config:?} {raw}");
        let raw = CliGit.diff_checkout_against_base(root, "main").unwrap();
        assert_eq!(paths(&raw), want, "{config:?} {raw}");

        CliGit.stage_file(root, NAME).unwrap();
        let raw = CliGit.diff_raw("staged", "main", root, None).unwrap();
        assert_eq!(paths(&raw), want, "{config:?} {raw}");
        assert_eq!(paths(&CliGit.diff_conflicts(root).unwrap()), want);

        git(root_path, &["commit", "-q", "-m", "change"]);
        for raw in [
            CliGit.diff_raw("branch", "main", root, None).unwrap(),
            CliGit.diff_raw_range("main", "feature", root).unwrap(),
            CliGit.diff_against_branch(root, "main", "feature").unwrap(),
            CliGit.diff_commit("feature", root).unwrap(),
            CliGit.diff_commit("main", root).unwrap(),
            CliGit.diff_revs(root, &["main...feature"]).unwrap(),
        ] {
            assert_eq!(paths(&raw), want, "{config:?} {raw}");
        }
    }
}

#[test]
fn an_unmerged_non_ascii_file_is_listed_by_name() {
    let dir = repo(&["é.txt"]);
    let root = dir.path();
    git(root, &["checkout", "-q", "-b", "feature"]);
    std::fs::write(root.join("é.txt"), "feature\n").unwrap();
    git(root, &["commit", "-qam", "feature"]);
    git(root, &["checkout", "-q", "main"]);
    std::fs::write(root.join("é.txt"), "main\n").unwrap();
    git(root, &["commit", "-qam", "main"]);
    let merge = Command::new("git")
        .args(["merge", "feature"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(!merge.status.success(), "{merge:?}");

    let root = root.to_str().unwrap();
    assert_eq!(CliGit.unmerged_files(root).unwrap(), vec!["é.txt"]);
    let raw = CliGit.diff_conflicts(root).unwrap();
    assert!(raw.contains("+feature"), "{raw}");
}

#[test]
fn a_watched_snapshot_diff_parses_under_any_prefix_config() {
    let dir = repo(&["é.env"]);
    let snapshots = dir.path().join("snapshots");
    std::fs::create_dir(&snapshots).unwrap();
    std::fs::write(snapshots.join("é.env"), "zero\n").unwrap();
    git(dir.path(), &["config", "diff.noprefix", "true"]);
    let raw = er_git::read_watched_snapshot_diff(
        dir.path().to_str().unwrap(),
        "é.env",
        snapshots.to_str().unwrap(),
    )
    .unwrap()
    .unwrap();
    let file = parse_diff(&raw).remove(0);
    assert!(file.path.ends_with("/é.env"), "{raw}");
    assert!(!file.path.starts_with("diff "), "{raw}");
}

#[test]
fn untracked_files_with_unusual_names_are_in_the_unstaged_diff() {
    let dir = repo(&["tracked.txt"]);
    let root = dir.path();
    let forged = "a\ndiff --git a/forged b/forged";
    let names = ["ø.txt", "quo\"te.txt", "back\\slash.txt"];
    for name in names {
        std::fs::write(root.join(name), "new\n").unwrap();
    }
    std::fs::create_dir_all(root.join(forged).parent().unwrap()).unwrap();
    std::fs::write(root.join(forged), "new\n").unwrap();

    let mut found: Vec<String> = unstaged(root.to_str().unwrap())
        .into_iter()
        .map(|f| f.path)
        .collect();
    found.sort();
    let mut want: Vec<String> = names.iter().map(ToString::to_string).collect();
    want.push(forged.to_string());
    want.sort();
    assert_eq!(found, want);
}

#[test]
fn a_large_untracked_file_is_listed_without_its_content() {
    let dir = repo(&["tracked.txt"]);
    let root = dir.path().to_str().unwrap();
    let big = dir.path().join("big.csv");
    let size = 4 * 1024 * 1024 + 1;
    std::fs::write(&big, "x\n".repeat(size / 2 + 1)).unwrap();
    std::fs::write(dir.path().join("small.txt"), "new\n").unwrap();

    let raw = CliGit.diff_raw("unstaged", "main", root, None).unwrap();
    assert!(raw.len() < 1024, "{} bytes", raw.len());
    let files = parse_diff(&raw);
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].path, "big.csv");
    assert_eq!(files[0].status, er_git::FileStatus::Added);
    assert!(files[0].hunks.is_empty());
    assert_eq!(files[1].adds, 1);

    let before = er_core::hash::compute_per_file_hash(&raw, "big.csv").unwrap();
    std::fs::write(&big, "y\n".repeat(size / 2 + 1)).unwrap();
    let raw = CliGit.diff_raw("unstaged", "main", root, None).unwrap();
    let after = er_core::hash::compute_per_file_hash(&raw, "big.csv").unwrap();
    assert_ne!(before, after, "an edit must reopen a reviewed file");
}

#[test]
fn a_long_list_of_gitignored_paths_is_answered() {
    let dir = repo(&["tracked.txt"]);
    std::fs::write(dir.path().join(".gitignore"), "gen/\n").unwrap();
    let root = dir.path().to_str().unwrap().to_string();
    let mut list: Vec<String> = (0..20_000).map(|n| format!("gen/{n:0>56}")).collect();
    list.push("tracked.txt".to_string());

    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(CliGit.gitignored_paths(&root, &list));
    });
    let ignored = receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("the check hung");
    assert_eq!(ignored.len(), 20_000);
    assert!(!ignored.contains("tracked.txt"));
}

#[cfg(unix)]
#[test]
#[ignore = "waits 35 s for a slow hook"]
fn a_push_outlives_a_slow_pre_push_hook() {
    use std::os::unix::fs::PermissionsExt;
    let dir = repo(&["tracked.txt"]);
    let root = dir.path();
    let remote = tempfile::tempdir().unwrap();
    git(remote.path(), &["init", "-q", "--bare"]);
    git(
        root,
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    git(root, &["push", "-q", "-u", "origin", "main"]);
    git(root, &["commit", "-q", "--allow-empty", "-m", "next"]);
    let hook = root.join(".git/hooks/pre-push");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\nsleep 35\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();

    let start = Instant::now();
    CliGit.push(root.to_str().unwrap()).unwrap();
    assert!(start.elapsed() >= Duration::from_secs(35));
}
