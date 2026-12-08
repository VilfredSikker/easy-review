use std::path::Path;
use std::process::Command as Git;

use super::*;

fn fake() -> Arc<FakeGit> {
    Arc::new(
        FakeGit::default()
            .with_is_merge_in_progress(false)
            .with_current_branch(Ok("feature".to_string()))
            .with_diff_shortstat((0, 0, 0))
            .with_diff_raw(Ok(RAW.to_string()))
            .with_diff_raw_file(Ok(RAW.to_string())),
    )
}

fn fetches(git: &FakeGit) -> usize {
    git.calls()
        .iter()
        .filter(|call| call.starts_with("diff_raw("))
        .count()
}

fn switch(handle: &WorkspaceHandle, key: TabKey, mode: DiffMode) -> anyhow::Result<Reply> {
    let command = Command::SetDiffMode {
        key,
        mode,
        pr_number: None,
    };
    Ok(handle.send_and_wait_with(command, WAIT)?)
}

fn shown(handle: &WorkspaceHandle, key: TabKey) -> anyhow::Result<Arc<crate::TabContent>> {
    content_of(&handle.view(), key)
}

#[test]
fn a_tour_round_trip_keeps_the_loaded_diff() -> anyhow::Result<()> {
    with_root(|repo| {
        let git = fake();
        let handle = actor_over(Arc::clone(&git));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let branch = shown(&handle, key)?;
        let loaded = fetches(&git);

        switch(&handle, key, DiffMode::Tour)?;
        let tour = shown(&handle, key)?;
        assert_eq!(tour.tab.mode, DiffMode::Tour);
        assert!(
            Arc::ptr_eq(&tour.diff, &branch.diff),
            "the tour fetched again"
        );
        assert!(tour.mode_revision > branch.mode_revision);
        assert_eq!(tour.context.diff_hash, branch.context.diff_hash);
        assert_eq!(
            tour.context.branch_diff_hash,
            branch.context.branch_diff_hash
        );

        switch(&handle, key, DiffMode::Branch)?;
        let back = shown(&handle, key)?;
        assert_eq!(back.tab.mode, DiffMode::Branch);
        assert!(
            Arc::ptr_eq(&back.diff, &branch.diff),
            "the way back fetched again"
        );
        assert_eq!(fetches(&git), loaded);
        Ok(())
    })
}

#[test]
fn a_refresh_after_the_switch_fetches_again() -> anyhow::Result<()> {
    with_root(|repo| {
        let git = fake();
        let handle = actor_over(Arc::clone(&git));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        switch(&handle, key, DiffMode::Tour)?;
        let tour = shown(&handle, key)?;
        let before = fetches(&git);

        handle.send_and_wait_with(super::refresh(key), WAIT)?;
        let refreshed = shown(&handle, key)?;
        assert!(fetches(&git) > before, "a refresh trusted the kept diff");
        assert!(!Arc::ptr_eq(&refreshed.diff, &tour.diff));
        assert!(refreshed.diff.revision > tour.diff.revision);
        Ok(())
    })
}

#[test]
fn a_context_count_makes_the_switch_fetch() -> anyhow::Result<()> {
    with_root(|repo| {
        let git = fake();
        let handle = actor_over(Arc::clone(&git));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let path = "src/a.rs".to_string();
        let lines = 20;
        handle.send_and_wait_with(Command::SetFileContext { key, path, lines }, WAIT)?;
        let widened = shown(&handle, key)?;
        assert!(!widened.diff.context.is_empty());
        let before = fetches(&git);

        switch(&handle, key, DiffMode::Tour)?;
        let tour = shown(&handle, key)?;
        assert!(fetches(&git) > before, "the switch kept a widened file");
        assert!(tour.diff.context.is_empty());
        assert!(!Arc::ptr_eq(&tour.diff, &widened.diff));
        Ok(())
    })
}

#[test]
fn only_the_tour_and_its_source_share_a_diff() -> anyhow::Result<()> {
    with_root(|repo| {
        let git = fake();
        let handle = actor_over(Arc::clone(&git));
        let key = TabKey::next();
        load(&handle, key, repo)?;

        let before = fetches(&git);
        switch(&handle, key, DiffMode::Unstaged)?;
        let unstaged = shown(&handle, key)?;
        assert!(fetches(&git) > before, "Unstaged reused the branch diff");

        let before = fetches(&git);
        switch(&handle, key, DiffMode::Tour)?;
        let tour = shown(&handle, key)?;
        assert!(fetches(&git) > before, "a tour reused the unstaged diff");
        assert!(!Arc::ptr_eq(&tour.diff, &unstaged.diff));
        Ok(())
    })
}

fn pr_fetches(github: &FakeGitHub) -> usize {
    github
        .calls()
        .iter()
        .filter(|call| call.starts_with("pr_diff("))
        .count()
}

#[test]
fn a_checked_out_branchs_pr_tour_and_its_branch_view_each_fetch() -> anyhow::Result<()> {
    with_root(|repo| {
        let git = fake();
        let github = Arc::new(FakeGitHub::default().with_pr_diff(Ok(RAW.to_string())));
        let handle = spawn(WorkspaceDeps::new(Ports {
            git: git.clone(),
            github: github.clone(),
        }));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let branch = shown(&handle, key)?;
        assert!(branch.tab.checkout_root.is_some());

        let tour = Command::SetDiffMode {
            key,
            mode: DiffMode::Tour,
            pr_number: Some(7),
        };
        handle.send_and_wait_with(tour, WAIT)?;
        let toured = shown(&handle, key)?;
        assert!(!toured.tab.tour_is_pr);
        assert_eq!(pr_fetches(&github), 1, "the tour read the working tree");

        let before = fetches(&git);
        switch(&handle, key, DiffMode::Branch)?;
        let back = shown(&handle, key)?;
        assert!(fetches(&git) > before, "the branch view kept the PR diff");
        assert!(!Arc::ptr_eq(&back.diff, &toured.diff));
        Ok(())
    })
}

#[cfg(test)]
fn run_git(dir: &str, args: &[&str]) {
    let out = Git::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|error| panic!("git {args:?}: {error}"));
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

fn write(dir: &str, path: &str, text: &str) {
    let path = Path::new(dir).join(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
    }
    std::fs::write(path, text).unwrap_or_else(|e| panic!("{e}"));
}

fn feature_repo(dir: &str) {
    run_git(dir, &["init", "-q", "-b", "main"]);
    for (key, value) in [
        ("user.name", "t"),
        ("user.email", "t@t"),
        ("commit.gpgsign", "false"),
    ] {
        run_git(dir, &["config", key, value]);
    }
    write(dir, "src/a.rs", "one\n");
    run_git(dir, &["add", "."]);
    run_git(dir, &["commit", "-q", "-m", "base"]);
    run_git(dir, &["checkout", "-q", "-b", "feature"]);
    write(dir, "src/a.rs", "two\n");
    run_git(dir, &["commit", "-q", "-am", "change"]);
}

fn paths(content: &crate::TabContent) -> Vec<String> {
    content.diff.files.iter().map(|f| f.path.clone()).collect()
}

#[test]
fn a_switch_after_a_refresh_shows_the_refreshed_diff() -> anyhow::Result<()> {
    with_root(|repo| {
        feature_repo(repo);
        let handle = spawn(WorkspaceDeps::new(Ports {
            git: Arc::new(er_git::CliGit),
            github: Arc::new(FakeGitHub::default()),
        }));
        let key = TabKey::next();
        let tab = working_tab(repo);
        let mode = Some(DiffMode::Branch);
        handle.send_and_wait_with(Command::LoadTab { key, tab, mode }, WAIT)?;
        switch(&handle, key, DiffMode::Tour)?;
        let tour = shown(&handle, key)?;
        assert_eq!(paths(&tour), ["src/a.rs"]);

        write(repo, "src/b.rs", "new\n");
        run_git(repo, &["add", "."]);
        run_git(repo, &["commit", "-q", "-m", "more"]);
        handle.send_and_wait_with(super::refresh(key), WAIT)?;
        let refreshed = shown(&handle, key)?;
        assert_eq!(paths(&refreshed), ["src/a.rs", "src/b.rs"]);

        switch(&handle, key, DiffMode::Branch)?;
        let back = shown(&handle, key)?;
        assert_eq!(back.tab.mode, DiffMode::Branch);
        assert_eq!(paths(&back), ["src/a.rs", "src/b.rs"]);
        assert!(Arc::ptr_eq(&back.diff, &refreshed.diff));
        assert_eq!(back.context.diff_hash, refreshed.context.diff_hash);
        Ok(())
    })
}

fn cli_actor() -> WorkspaceHandle {
    spawn(WorkspaceDeps::new(Ports {
        git: Arc::new(er_git::CliGit),
        github: Arc::new(FakeGitHub::default()),
    }))
}

#[test]
fn a_commit_without_a_refresh_is_fetched_by_the_switch() -> anyhow::Result<()> {
    with_root(|repo| {
        feature_repo(repo);
        let handle = cli_actor();
        let key = TabKey::next();
        let tab = working_tab(repo);
        let mode = Some(DiffMode::Branch);
        handle.send_and_wait_with(Command::LoadTab { key, tab, mode }, WAIT)?;
        let branch = shown(&handle, key)?;
        assert_eq!(paths(&branch), ["src/a.rs"]);

        write(repo, "src/b.rs", "new\n");
        run_git(repo, &["add", "."]);
        run_git(repo, &["commit", "-q", "-m", "more"]);
        switch(&handle, key, DiffMode::Tour)?;
        let tour = shown(&handle, key)?;
        assert_eq!(paths(&tour), ["src/a.rs", "src/b.rs"]);
        assert!(!Arc::ptr_eq(&tour.diff, &branch.diff));
        Ok(())
    })
}

#[test]
fn a_base_moved_without_a_refresh_is_fetched_by_the_switch() -> anyhow::Result<()> {
    with_root(|repo| {
        feature_repo(repo);
        let handle = cli_actor();
        let key = TabKey::next();
        let tab = working_tab(repo);
        let mode = Some(DiffMode::Branch);
        handle.send_and_wait_with(Command::LoadTab { key, tab, mode }, WAIT)?;
        let branch = shown(&handle, key)?;
        assert_eq!(paths(&branch), ["src/a.rs"]);

        run_git(repo, &["branch", "-f", "main", "feature"]);
        switch(&handle, key, DiffMode::Tour)?;
        let tour = shown(&handle, key)?;
        assert!(paths(&tour).is_empty(), "{:?}", paths(&tour));
        Ok(())
    })
}

fn branch_view(repo: &str) -> TabDescriptor {
    TabDescriptor {
        kind: TabKind::LocalBranch,
        branch: Some("feature".to_string()),
        ..working_tab(repo)
    }
}

#[test]
fn a_branch_checked_out_between_loads_is_fetched_again() -> anyhow::Result<()> {
    with_root(|repo| {
        feature_repo(repo);
        run_git(repo, &["checkout", "-q", "main"]);
        let handle = cli_actor();
        let key = TabKey::next();
        let tab = branch_view(repo);
        let mode = Some(DiffMode::Branch);
        handle.send_and_wait_with(Command::LoadTab { key, tab, mode }, WAIT)?;
        let branch = shown(&handle, key)?;
        assert_eq!(branch.tab.checkout_root, None);

        let parent = Path::new(repo)
            .parent()
            .unwrap_or_else(|| panic!("no parent"));
        let checkout = parent.join("checkout").to_string_lossy().into_owned();
        run_git(repo, &["worktree", "add", "-q", &checkout, "feature"]);
        write(&checkout, "src/b.rs", "new\n");
        switch(&handle, key, DiffMode::Tour)?;
        let tour = shown(&handle, key)?;
        assert!(tour.tab.checkout_root.is_some());
        assert_eq!(paths(&tour), ["src/a.rs", "src/b.rs"]);
        Ok(())
    })
}

#[test]
fn a_pr_diffs_tour_with_none_on_disk_lands_its_mode() -> anyhow::Result<()> {
    with_root(|repo| {
        let git = Arc::new(
            FakeGit::default()
                .with_is_merge_in_progress(false)
                .with_current_branch(Ok("feature".to_string()))
                .with_diff_shortstat((0, 0, 0))
                .with_diff_raw(Ok(RAW.to_string()))
                .with_diff_raw_file(Ok(RAW.to_string()))
                .with_fetch(Ok(())),
        );
        let github = Arc::new(
            FakeGitHub::default()
                .with_pr_base_branch_and_commits(Ok(("main".to_string(), Vec::new())))
                .with_fetch_pr_base_ref(Ok("origin/main".to_string()))
                .with_pr_diff(Ok(RAW.to_string())),
        );
        let handle = spawn(WorkspaceDeps::new(Ports {
            git: git.clone(),
            github: github.clone(),
        }));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let pr = Command::SetDiffMode {
            key,
            mode: DiffMode::PrDiff,
            pr_number: Some(7),
        };
        handle.send_and_wait_with(pr, WAIT)?;
        let pr_diff = shown(&handle, key)?;

        switch(&handle, key, DiffMode::Tour)?;
        let toured = shown(&handle, key)?;
        assert_eq!(toured.tab.mode, DiffMode::Tour);
        assert!(toured.tab.tour_is_pr, "the tour left the PR");
        assert!(toured.ai.state.tour.is_none());
        assert!(Arc::ptr_eq(&toured.diff, &pr_diff.diff));
        Ok(())
    })
}
