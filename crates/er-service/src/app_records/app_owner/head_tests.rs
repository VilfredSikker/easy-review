use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use er_core::activity::{ActivityArea, ActivityEntry, ActivityTrigger};
use er_core::knowledge::{KnowledgeDoc, KnowledgeSource};
use er_git::CliGit;
use er_github::ports::Ports;
use er_protocol::ResourceKey;
use er_store::kinds::activity::load_journal;

use super::{AppOwner, SidebarOwner};
use crate::repo_marks::HEAD_MOVED;
use crate::setup::offer::{RepoSetups, SetupCheck};

const REMOTE: &str = "northwind/ledger";

#[cfg(test)]
fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(root)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@ledger.test")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@ledger.test")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn commit(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", path]);
}

struct Repo {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    storage: std::path::PathBuf,
}

impl Repo {
    fn root(&self) -> String {
        self.root.to_string_lossy().into_owned()
    }
}

fn repo() -> Repo {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ledger");
    let storage = dir.path().join("storage");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    commit(&root, "CLAUDE.md", "keep the ledger balanced");
    commit(&root, "src/posting.rs", "fn post() {}");
    git(&root, &["branch", "feature"]);
    Repo {
        _dir: dir,
        root,
        storage,
    }
}

fn on_branch(repo: &Repo, branch: &str, path: &str, text: &str) {
    git(&repo.root, &["checkout", "-q", branch]);
    commit(&repo.root, path, text);
    git(&repo.root, &["checkout", "-q", "main"]);
}

fn owner() -> AppOwner {
    AppOwner::new(
        Arc::new(Mutex::new(HashMap::new())),
        Arc::new(Mutex::new(HashMap::new())),
        Arc::new(Mutex::new(HashMap::new())),
        Arc::new(Mutex::new(Some("me".into()))),
        crate::app_records::inbox::InboxState::default(),
    )
}

fn setups() -> RepoSetups {
    let ports = Ports {
        git: Arc::new(CliGit),
        github: Arc::new(
            er_github::FakeGitHub::default()
                .with_get_repo_info(Ok(("northwind".into(), "ledger".into()))),
        ),
    };
    RepoSetups::new(ports, |_| {})
}

fn settled(setups: &RepoSetups, root: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while matches!(
        setups.state(root).map(|state| state.check),
        Some(SetupCheck::Checking)
    ) {
        assert!(Instant::now() < deadline, "the setup check never settled");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn knowledge_version(owner: &AppOwner, root: &str) -> u64 {
    let key = ResourceKey::Knowledge {
        remote: REMOTE.into(),
        root: root.into(),
    };
    owner
        .versions()
        .into_iter()
        .find(|(held, _)| *held == key)
        .map_or(0, |(_, version)| version)
}

fn watcher_entries() -> Vec<ActivityEntry> {
    load_journal("northwind", "ledger", &er_store::layout::store())
        .map(|journal| journal.entries)
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| matches!(&entry.trigger, ActivityTrigger::Watcher { reason } if reason == HEAD_MOVED))
        .collect()
}

fn route_src_to_a_doc() {
    er_store::kinds::knowledge::update_knowledge(
        "northwind",
        "ledger",
        &er_store::layout::store(),
        |knowledge| {
            knowledge.docs.push(KnowledgeDoc {
                id: "posting".into(),
                title: "Posting".into(),
                body: "How a posting lands.".into(),
                routes: vec!["src/**".into()],
                part: None,
                commit: None,
                checked_at: er_core::clock::now_rfc3339(),
                source: KnowledgeSource::User,
                edited: false,
                follows_part: false,
                extra: serde_json::Map::new(),
            });
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn a_default_branch_commit_bumps_the_generation_and_the_setup_revision_within_one_tick() {
    let repo = repo();
    let root = repo.root();
    er_store::root::with_process_test_storage_root(&repo.storage, || {
        let owner = owner();
        let setups = setups();
        owner.knowledge_version(REMOTE, &root);
        setups.check(&root);
        settled(&setups, &root);
        assert!(owner.watch_heads(&CliGit, &setups).is_empty());
        let head = owner.repo_head(REMOTE, &root).expect("the head was read");
        assert_eq!(head.branch, "main");
        let (generation, revision) = (owner.freshness_generation(REMOTE), setups.revision());
        let knowledge = knowledge_version(&owner, &root);

        on_branch(&repo, "feature", "src/feature.rs", "fn feature() {}");
        assert!(owner.watch_heads(&CliGit, &setups).is_empty());
        assert_eq!(owner.freshness_generation(REMOTE), generation);
        assert_eq!(setups.revision(), revision);
        assert_eq!(knowledge_version(&owner, &root), knowledge);
        assert!(watcher_entries().is_empty());

        on_branch(&repo, "main", "src/posting.rs", "fn post() { balance(); }");
        let moves = owner.watch_heads(&CliGit, &setups);

        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].from, head.sha);
        assert_ne!(moves[0].to, head.sha);
        assert_eq!(owner.freshness_generation(REMOTE), generation + 1);
        assert!(setups.revision() > revision);
        assert!(knowledge_version(&owner, &root) > knowledge);
        assert_eq!(owner.repo_head(REMOTE, &root).unwrap().sha, moves[0].to);
        let entries = watcher_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].area, ActivityArea::Setup);
        assert_eq!(entries[0].change.kind, HEAD_MOVED);
        assert_eq!(
            entries[0].change.subjects,
            vec!["src/posting.rs".to_string()]
        );

        settled(&setups, &root);
        assert!(owner.watch_heads(&CliGit, &setups).is_empty());
        assert_eq!(owner.freshness_generation(REMOTE), generation + 1);
        assert_eq!(watcher_entries().len(), 1);
    });
}

#[test]
fn a_move_journals_only_when_something_downstream_follows_it() {
    let repo = repo();
    let root = repo.root();
    er_store::root::with_process_test_storage_root(&repo.storage, || {
        let owner = owner();
        let setups = setups();
        owner.arch_map_version(REMOTE, &root);
        route_src_to_a_doc();
        owner.watch_heads(&CliGit, &setups);

        on_branch(&repo, "main", "README.md", "the ledger");
        assert_eq!(owner.watch_heads(&CliGit, &setups).len(), 1);
        assert_eq!(owner.freshness_generation(REMOTE), 1);
        assert!(watcher_entries().is_empty(), "no routed file moved");

        on_branch(&repo, "main", "src/posting.rs", "fn post() { audit(); }");
        assert_eq!(owner.watch_heads(&CliGit, &setups).len(), 1);
        assert_eq!(owner.freshness_generation(REMOTE), 2);
        let entries = watcher_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].area, ActivityArea::Knowledge);
        assert!(setups.roots().is_empty(), "an unheld setup is not checked");
    });
}

#[test]
fn a_queued_map_extract_counts_as_a_follower() {
    let repo = repo();
    let root = repo.root();
    er_store::root::with_process_test_storage_root(&repo.storage, || {
        let owner = owner();
        let queued = Arc::new(Mutex::new(Vec::new()));
        let held = Arc::clone(&queued);
        owner.set_map_queue(move |moved| {
            held.lock().unwrap().push(moved.to.clone());
            true
        });
        let setups = setups();
        owner.arch_map_version(REMOTE, &root);
        owner.watch_heads(&CliGit, &setups);

        on_branch(&repo, "main", "README.md", "the ledger");
        let moves = owner.watch_heads(&CliGit, &setups);

        assert_eq!(*queued.lock().unwrap(), vec![moves[0].to.clone()]);
        let entries = watcher_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].area, ActivityArea::Map);
    });
}
