use std::sync::{Arc, Mutex};

use er_protocol::ResourceKey;

use super::available_branches;
use crate::app_records::projects::{self, ProjectRecord, ProjectsFile};
use crate::app_records::sidebar::minimal_pr_info;
use crate::app_records::{AppOwner, SidebarOwner};

fn in_storage(test: impl FnOnce()) {
    let tmp = tempfile::tempdir().unwrap();
    er_engine::storage::with_test_storage_root(tmp.path(), test);
}

fn save(projects: Vec<ProjectRecord>) {
    let key = er_engine::store_registry::app_key::<ProjectsFile>().unwrap();
    let file = ProjectsFile {
        projects,
        active_id: None,
    };
    er_engine::store_registry::store()
        .write_durable(&key, &file)
        .unwrap();
    projects::invalidate_load_cache();
}

fn project(id: &str, remote: &str) -> ProjectRecord {
    ProjectRecord {
        id: id.into(),
        name: id.into(),
        root_path: format!("/src/{id}"),
        remote: Some(remote.into()),
        ..Default::default()
    }
}

fn owner() -> AppOwner {
    AppOwner::new(
        Default::default(),
        Default::default(),
        Default::default(),
        Arc::new(Mutex::new(Some("me".into()))),
        Default::default(),
    )
}

fn version(owner: &AppOwner, key: &ResourceKey) -> u64 {
    let versions = owner.versions().into_iter();
    let mut found = versions.filter(|(k, _)| k == key);
    found.next().map_or(0, |(_, version)| version)
}

#[test]
fn an_available_branch_error_names_the_command_once() {
    let fake = er_git::FakeGit::default().with_for_each_ref(Err(er_git::GitError::Failed {
        context: "git for-each-ref failed".to_string(),
        stderr: "fatal: not a git repository".to_string(),
    }));

    let text = available_branches(&fake, "/nonexistent-repo", &[])
        .expect_err("a failed for-each-ref must surface");

    assert_eq!(text.matches("git for-each-ref failed").count(), 1, "{text}");
    assert!(text.contains("fatal: not a git repository"), "{text}");
}

/// Tracking and untracking a branch write the record through the owner,
/// and a branch git does not know, or the checked-out one, is refused with
/// the command's text.
#[test]
fn a_branch_track_and_untrack_write_the_record() {
    in_storage(|| {
        save(vec![project("a", "acme/a")]);
        let owner = owner();
        let git = er_git::FakeGit::default()
            .with_show_ref_verify(Ok(true))
            .with_current_branch_show(Ok("main".into()));

        owner.track_branch(&git, "a", "feature").unwrap();
        assert_eq!(projects::load().projects[0].tracked_branches, ["feature"]);

        let refused = owner.untrack_branch(&git, "a", "main").unwrap_err();
        assert!(refused.contains("currently-checked-out"), "{refused}");
        owner.untrack_branch(&git, "a", "feature").unwrap();
        assert!(projects::load().projects[0].tracked_branches.is_empty());

        let missing = er_git::FakeGit::default().with_show_ref_verify(Ok(false));
        let refused = owner.track_branch(&missing, "a", "gone").unwrap_err();
        assert_eq!(refused, "Branch 'gone' does not exist locally");
    });
}

/// Deleting a project moves `projects`, and drops its remote's cached PRs
/// only when no other project shares the remote.
#[test]
fn a_deleted_project_takes_its_remote_prs_when_none_shares_them() {
    in_storage(|| {
        save(vec![
            project("a", "acme/a"),
            project("b", "acme/shared"),
            project("c", "Acme/Shared"),
        ]);
        let owner = owner();
        owner.cache_pr("acme/a", minimal_pr_info(1, "one"));
        owner.cache_pr("acme/shared", minimal_pr_info(2, "two"));
        let listed = version(&owner, &ResourceKey::Projects);

        owner.delete_project_and_its_prs("b").unwrap();
        assert!(
            version(&owner, &ResourceKey::Projects) > listed,
            "the delete did not move projects"
        );
        assert!(owner.cached_pr("acme/shared", |_| true).is_some());

        owner.delete_project_and_its_prs("a").unwrap();
        assert!(owner.cached_pr("acme/a", |_| true).is_none());
    });
}

/// A track and an untrack refresh the project's metadata themselves, so
/// `branches` gains and loses the row with no other call.
#[test]
fn a_branch_track_and_untrack_move_the_branch_rows() {
    in_storage(|| {
        save(vec![project("a", "acme/a")]);
        let owner = owner();
        let git = er_git::FakeGit::default()
            .with_show_ref_verify(Ok(true))
            .with_current_branch(Ok("main".into()))
            .with_current_branch_show(Ok("main".into()))
            .with_rev_parse_verify(Ok(Some("0".repeat(40))))
            .with_list_worktrees(Ok(Vec::new()))
            .with_for_each_ref(Ok("main|origin/main\nfeature|origin/feature\n".into()))
            .with_branch_merged(Ok(String::new()));
        owner.refresh_meta(&git, "");
        let key = ResourceKey::Branches {
            project: "a".into(),
        };
        let lists_feature = |owner: &AppOwner| {
            let (_, branches) = owner.branches("a");
            branches.local_branches.iter().any(|b| b.name == "feature")
        };
        assert!(!lists_feature(&owner), "feature is not tracked yet");
        let listed = version(&owner, &key);

        owner.track_branch(&git, "a", "feature").unwrap();
        assert!(lists_feature(&owner), "the track left the rows stale");
        let tracked = version(&owner, &key);
        assert!(tracked > listed, "the track did not move branches");

        owner.untrack_branch(&git, "a", "feature").unwrap();
        assert!(!lists_feature(&owner), "the untrack left the rows stale");
        assert!(
            version(&owner, &key) > tracked,
            "the untrack did not move branches"
        );
    });
}
