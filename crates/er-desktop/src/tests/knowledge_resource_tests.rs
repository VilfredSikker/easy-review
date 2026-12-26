use std::fmt::Write as _;
use std::path::Path;
use std::process::Command as Process;
use std::sync::Arc;

use er_protocol::{
    Command, ErErrorKind, Freshness, Knowledge, KnowledgeEdit, Resource, ResourceKey,
};
use er_service::test_support::{er_git, er_github, er_store};

use super::{review_flow_test_state, ReviewFlowTestDir};
use crate::resources;
use crate::state::DesktopState;

const REMOTE: &str = "northwind/ledger";

#[cfg(test)]
fn git(root: &Path, args: &[&str]) -> String {
    let out = Process::new("git")
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(root)
        .env("GIT_AUTHOR_NAME", "Ledger Dev")
        .env("GIT_AUTHOR_EMAIL", "dev@northwind.test")
        .env("GIT_COMMITTER_NAME", "Ledger Dev")
        .env("GIT_COMMITTER_EMAIL", "dev@northwind.test")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit(root: &Path, path: &str, lines: usize, word: &str) -> String {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    let mut text = String::new();
    for n in 0..lines {
        let _ = writeln!(text, "{word} {n}");
    }
    std::fs::write(full, text).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", path]);
    git(root, &["rev-parse", "HEAD"])
}

struct Ledger {
    dir: ReviewFlowTestDir,
    root: String,
}

fn ledger() -> Ledger {
    let dir = ReviewFlowTestDir::new();
    let root = dir.path().join("ledger");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    commit(&root, "src/post/entry.rs", 100, "post");
    Ledger {
        root: root.to_string_lossy().into_owned(),
        dir,
    }
}

fn in_storage(ledger: &Ledger, test: impl FnOnce(&DesktopState)) {
    let storage = ledger.dir.path().join("storage");
    er_store::root::with_process_test_storage_root(storage, || {
        let mut state = review_flow_test_state(&ledger.dir);
        state.ports = er_github::Ports::with_git(Arc::new(er_git::CliGit));
        test(&state);
    });
}

fn key(root: &str) -> ResourceKey {
    ResourceKey::Knowledge {
        remote: REMOTE.into(),
        root: root.into(),
    }
}

fn fetch(state: &DesktopState, root: &str) -> (u64, Knowledge) {
    let fetched = resources::fetch(state, key(root)).unwrap();
    let Resource::Knowledge(knowledge) = fetched.value else {
        panic!("not knowledge: {:?}", fetched.value);
    };
    (fetched.version.0, *knowledge)
}

fn edit(state: &DesktopState, edit: KnowledgeEdit) -> er_protocol::Ack {
    resources::send(
        state,
        Command::KnowledgeEdit {
            remote: REMOTE.into(),
            edit,
        },
    )
    .unwrap()
}

fn add_posting_doc(state: &DesktopState, root: &str) {
    fetch(state, root);
    edit(
        state,
        KnowledgeEdit::Add {
            title: "Posting entries".into(),
            body: "Entries post through `ledger::post`.".into(),
            routes: vec!["src/post/**".into()],
        },
    );
}

#[test]
fn an_edit_moves_the_version_and_names_the_key_in_its_ack() {
    let ledger = ledger();
    in_storage(&ledger, |state| {
        let (before, empty) = fetch(state, &ledger.root);
        assert!(empty.docs.is_empty());

        let ack = edit(
            state,
            KnowledgeEdit::Add {
                title: "Posting entries".into(),
                body: "Entries post through `ledger::post`.".into(),
                routes: vec!["src/post/**".into()],
            },
        );

        let changed = ack
            .changed
            .iter()
            .find(|change| change.key == key(&ledger.root))
            .expect("the ack names the knowledge key");
        let (after, knowledge) = fetch(state, &ledger.root);
        assert!(after > before);
        assert_eq!(changed.version.0, after);
        assert_eq!(knowledge.docs.len(), 1);
        assert_eq!(knowledge.docs[0].freshness, Freshness::Current);
        assert!(knowledge.head.is_some());
        assert!(state.app_owner.publish().is_empty());
    });
}

#[test]
fn a_default_branch_commit_with_no_write_moves_the_version_and_the_freshness() {
    let ledger = ledger();
    in_storage(&ledger, |state| {
        add_posting_doc(state, &ledger.root);
        let setups = state.service.repo_setups();
        state.app_owner.watch_heads(&*state.ports.git, setups);
        let (before, current) = fetch(state, &ledger.root);
        assert_eq!(current.docs[0].freshness, Freshness::Current);

        let head = commit(
            Path::new(&ledger.root),
            "src/post/entry.rs",
            100,
            "rewritten",
        );
        let moves = state.app_owner.watch_heads(&*state.ports.git, setups);

        assert_eq!(moves.len(), 1);
        let version = resources::version(state, key(&ledger.root)).unwrap().0;
        assert!(version > before);
        let (after, moved) = fetch(state, &ledger.root);
        assert_eq!(after, version);
        assert_eq!(moved.head.as_deref(), Some(head.as_str()));
        assert_eq!(moved.docs[0].freshness, Freshness::OutOfDate);
        assert_eq!(moved.docs[0].most_changed[0].path, "src/post/entry.rs");
    });
}

#[test]
fn mark_as_checked_stamps_the_default_branch_head() {
    let ledger = ledger();
    in_storage(&ledger, |state| {
        add_posting_doc(state, &ledger.root);
        let setups = state.service.repo_setups();
        state.app_owner.watch_heads(&*state.ports.git, setups);
        commit(
            Path::new(&ledger.root),
            "src/post/entry.rs",
            100,
            "rewritten",
        );
        state.app_owner.watch_heads(&*state.ports.git, setups);
        let (_, stale) = fetch(state, &ledger.root);
        assert_eq!(stale.docs[0].freshness, Freshness::OutOfDate);

        edit(
            state,
            KnowledgeEdit::MarkChecked {
                id: stale.docs[0].id.clone(),
            },
        );

        let (_, checked) = fetch(state, &ledger.root);
        assert_eq!(checked.docs[0].commit, checked.head);
        assert_eq!(checked.docs[0].freshness, Freshness::Current);
    });
}

#[test]
fn an_edit_of_a_missing_doc_is_not_found_and_following_a_part_is_not_available() {
    let ledger = ledger();
    in_storage(&ledger, |state| {
        fetch(state, &ledger.root);
        let send = |edit| {
            resources::send(
                state,
                Command::KnowledgeEdit {
                    remote: REMOTE.into(),
                    edit,
                },
            )
            .unwrap_err()
        };

        let missing = send(KnowledgeEdit::Delete { id: "d-1".into() });
        let follow = send(KnowledgeEdit::FollowPart { id: "d-1".into() });

        assert_eq!(missing.kind, ErErrorKind::NotFound);
        assert_eq!(follow.kind, ErErrorKind::Unsupported);
    });
}
