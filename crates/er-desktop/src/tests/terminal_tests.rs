use er_service::front_end::tabs_record::{TabDescriptor, TabKind};
use er_service::test_support::er_github;
use er_service::{AppCommand, OpenTarget};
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

fn feature_tab(root: &Path) -> TabDescriptor {
    TabDescriptor {
        kind: TabKind::LocalBranch,
        branch: Some("feature".into()),
        base_ref: Some("main".into()),
        ..content_routes::working_tab(root.to_string_lossy().into_owned())
    }
}

fn pr_tab(root: &Path, pr_number: u64) -> TabDescriptor {
    let tab = content_routes::pr_tab(&OpenTarget::PrReview {
        project_id: "widgets".into(),
        remote: "acme/widgets".into(),
        pr_number,
        repo_root: at(root),
    })
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((&tab.kind, &tab.branch), (&TabKind::LocalPr, &None));
    tab
}

fn list_pr(state: &DesktopState, remote: &str, number: u64, head_ref: &str) {
    let pr = serde_json::from_value(serde_json::json!({
        "number": number, "title": "", "head_ref": head_ref, "state": "OPEN",
        "is_draft": false, "author": ""
    }))
    .unwrap_or_else(|e| panic!("{e}"));
    let mut cache = state
        .app_owner
        .pr_cache()
        .lock()
        .unwrap_or_else(|e| panic!("{e}"));
    cache.insert(remote.into(), vec![pr]);
}

fn try_open(state: &DesktopState, id: &str) -> Result<TabShell, er_protocol::ErError> {
    open_tab_shell(state, id, |cwd| sh(Path::new(cwd)), |_| {})
}

fn open(state: &DesktopState, id: &str) -> TabShell {
    try_open(state, id).unwrap_or_else(|e| panic!("{id}: {e:?}"))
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
        list_pr(&state, "Acme/Widgets", 7, "feature");
        for tab in [feature_tab(&root), pr_tab(&root, 7)] {
            let kind = tab.kind.clone();
            let id = unloaded_tab(&state, tab);
            let shell = open(&state, &id);
            assert_eq!(shell.folder, at(&worktree), "{kind:?}");
            assert_eq!(shell.checkout, Some(at(&worktree)));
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
        for tab in [content_routes::working_tab(at(&root)), feature_tab(&root)] {
            let id = unloaded_tab(&state, tab);
            let shell = open(&state, &id);
            assert_eq!((shell.folder, shell.checkout), (at(&root), None));
        }
    });
}

#[test]
fn a_pr_whose_head_branch_is_not_listed_for_its_repo_opens_in_the_tabs_repo() {
    with_storage(|dir| {
        let root = repo(dir);
        add_worktree(dir, &root, "wt");
        let state = state_over(dir, er_github::Ports::cli());
        list_pr(&state, "acme/gadgets", 7, "feature");
        let id = unloaded_tab(&state, pr_tab(&root, 7));
        let shell = open(&state, &id);
        assert_eq!((shell.folder, shell.checkout), (at(&root), None));
    });
}

#[test]
fn a_live_shell_whose_branch_is_checked_out_nowhere_names_no_checkout() {
    with_storage(|dir| {
        let root = repo(dir);
        let worktree = add_worktree(dir, &root, "wt");
        let state = state_over(dir, er_github::Ports::cli());
        let id = unloaded_tab(&state, feature_tab(&root));
        assert_eq!(open(&state, &id).folder, at(&worktree));

        git(&worktree, &["checkout", "-q", "--detach"]);
        let shell = open(&state, &id);
        assert_eq!((shell.folder, shell.checkout), (at(&worktree), None));
    });
}

#[test]
fn a_worktree_deleted_by_hand_leaves_the_shell_in_the_tabs_repo() {
    with_storage(|dir| {
        let root = repo(dir);
        let worktree = add_worktree(dir, &root, "wt");
        std::fs::remove_dir_all(&worktree).unwrap_or_else(|e| panic!("{e}"));
        let state = state_over(dir, er_github::Ports::cli());
        let id = unloaded_tab(&state, feature_tab(&root));
        let shell = open(&state, &id);
        assert_eq!((shell.folder, shell.checkout), (at(&root), None));
        run(&state, &id, "touch here");
        wait_until("the command", || root.join("here").exists());
    });
}

#[test]
fn a_shell_whose_folder_is_gone_is_refused_by_name() {
    with_storage(|dir| {
        let root = repo(dir);
        let state = state_over(dir, er_github::Ports::cli());
        let id = unloaded_tab(&state, content_routes::working_tab(at(&root)));
        std::fs::remove_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
        let refused = try_open(&state, &id).map_err(|e| e.message);
        assert_eq!(refused, Err(format!("{} is not a folder", at(&root))));
        assert!(!crate::terminal::is_open(&state.terminals, &id));
    });
}

#[test]
fn a_live_shell_is_shown_again_after_its_folder_is_gone() {
    with_storage(|dir| {
        let root = repo(dir);
        let state = state_over(dir, er_github::Ports::cli());
        let id = unloaded_tab(&state, content_routes::working_tab(at(&root)));
        open(&state, &id);
        std::fs::remove_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(open(&state, &id).folder, at(&root));
    });
}

#[test]
fn a_remote_pr_with_no_local_repo_still_gets_a_shell() {
    with_storage(|dir| {
        let state = state_over(dir, er_github::Ports::cli());
        let tab = content_routes::pr_tab(&OpenTarget::RemotePr {
            owner: "acme".into(),
            repo: "widgets".into(),
            number: 7,
            repo_root: String::new(),
        });
        let id = unloaded_tab(&state, tab.unwrap_or_else(|e| panic!("{e}")));
        let shell = open_tab_shell(&state, &id, crate::os_launch::shell_command, |_| {})
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!((shell.folder, shell.checkout), (String::new(), None));
    });
}

#[test]
fn a_live_shell_names_its_own_folder_after_the_branch_moves_to_another() {
    with_storage(|dir| {
        let root = repo(dir);
        let first = add_worktree(dir, &root, "wt1");
        let state = state_over(dir, er_github::Ports::cli());
        let id = unloaded_tab(&state, feature_tab(&root));
        assert_eq!(open(&state, &id).folder, at(&first));

        git(&first, &["checkout", "-q", "--detach"]);
        let second = add_worktree(dir, &root, "wt2");
        let shell = open(&state, &id);
        assert_eq!(
            (shell.folder, shell.checkout),
            (at(&first), Some(at(&second)))
        );

        crate::terminal::close(&state.terminals, &id);
        assert_eq!(open(&state, &id).folder, at(&second));
    });
}
