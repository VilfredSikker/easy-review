use er_service::front_end::tabs_record::{TabDescriptor, TabKind};
use er_service::test_support::er_github;
use er_service::AppCommand;
use std::path::{Path, PathBuf};

use super::diff_resource_tests::{state_over, with_storage};
use super::watcher_tests::{canonical, git};
use super::ReviewFlowTestDir;
use crate::direct::terminal::{open_tab_shell, TabShell};
use crate::resources::content_routes;
use crate::state::DesktopState;
use crate::terminal::tests::{sh, wait_until};

fn repo(dir: &ReviewFlowTestDir) -> PathBuf {
    let root = dir.path().join("repo");
    std::fs::create_dir_all(&root).unwrap_or_else(|e| panic!("repo dir: {e}"));
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["commit", "-q", "--allow-empty", "-m", "a"]);
    git(&root, &["branch", "feature"]);
    canonical(&root)
}

fn add_worktree(dir: &ReviewFlowTestDir, root: &Path, name: &str) -> PathBuf {
    let path = dir.path().join(name);
    git(
        root,
        &["worktree", "add", "-q", &path.to_string_lossy(), "feature"],
    );
    canonical(&path)
}

fn unloaded_tab(state: &DesktopState, tab: TabDescriptor) -> String {
    let added = state.service.registry().send(AppCommand::NewTab { tab });
    assert!(added.is_ok(), "{added:?}");
    format!("tab-{}", super::active_key(state).get())
}

fn feature_tab(root: &Path, kind: TabKind) -> TabDescriptor {
    TabDescriptor {
        pr_number: (kind == TabKind::LocalPr).then_some(7),
        kind,
        branch: Some("feature".into()),
        base_ref: Some("main".into()),
        ..content_routes::working_tab(root.to_string_lossy().into_owned())
    }
}

fn open(state: &DesktopState, id: &str) -> TabShell {
    open_tab_shell(state, id, |cwd| sh(Path::new(cwd)), |_| {})
        .unwrap_or_else(|e| panic!("{id}: {e:?}"))
}

fn run(state: &DesktopState, id: &str, command: &str) {
    let sessions = state.terminals.lock().unwrap_or_else(|e| panic!("{e}"));
    let session = sessions.get(id).unwrap_or_else(|| panic!("no {id}"));
    session
        .write(format!("{command}\n").into_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
}

fn at(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn a_tab_not_loaded_yet_opens_its_shell_in_the_worktree_of_its_branch() {
    with_storage(|dir| {
        let root = repo(dir);
        let worktree = add_worktree(dir, &root, "wt");
        let state = state_over(dir, er_github::Ports::cli());
        for kind in [TabKind::LocalBranch, TabKind::LocalPr] {
            let id = unloaded_tab(&state, feature_tab(&root, kind.clone()));
            let shell = open(&state, &id);
            assert_eq!(shell.folder, at(&worktree), "{kind:?}");
            assert_eq!(shell.checkout, shell.folder);
            run(&state, &id, "touch here");
            wait_until("the command", || worktree.join("here").exists());
            assert!(!root.join("here").exists());
            std::fs::remove_file(worktree.join("here")).unwrap_or_else(|e| panic!("{e}"));
        }
    });
}

#[test]
fn a_working_tab_and_a_branch_checked_out_nowhere_open_in_the_tabs_repo() {
    with_storage(|dir| {
        let root = repo(dir);
        let state = state_over(dir, er_github::Ports::cli());
        for tab in [
            content_routes::working_tab(at(&root)),
            feature_tab(&root, TabKind::LocalBranch),
        ] {
            let id = unloaded_tab(&state, tab);
            assert_eq!(open(&state, &id).folder, at(&root));
        }
    });
}

#[test]
fn a_live_shell_names_its_own_folder_after_the_branch_moves_to_another() {
    with_storage(|dir| {
        let root = repo(dir);
        let first = add_worktree(dir, &root, "wt1");
        let state = state_over(dir, er_github::Ports::cli());
        let id = unloaded_tab(&state, feature_tab(&root, TabKind::LocalBranch));
        assert_eq!(open(&state, &id).folder, at(&first));

        git(&first, &["checkout", "-q", "--detach"]);
        let second = add_worktree(dir, &root, "wt2");
        let shell = open(&state, &id);
        assert_eq!((shell.folder, shell.checkout), (at(&first), at(&second)));

        crate::terminal::close(&state.terminals, &id);
        assert_eq!(open(&state, &id).folder, at(&second));
    });
}
