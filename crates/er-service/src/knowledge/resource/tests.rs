use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

use super::*;
use er_core::knowledge::{ProposalFrom, ProposalTrigger};
use er_git::{CliGit, FakeGit};
use er_store::kinds::knowledge::{knowledge_key, update_knowledge};

const REMOTE: &str = "northwind/ledger";
const HEAD: &str = "89abcdef0123456789abcdef0123456789abcdef";

#[cfg(test)]
fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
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

fn lines(prefix: &str, count: usize) -> String {
    let mut text = String::new();
    for n in 0..count {
        let _ = writeln!(text, "{prefix} line {n}");
    }
    text
}

fn commit(root: &Path, path: &str, text: &str) -> String {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", path]);
    git(root, &["rev-parse", "HEAD"])
}

fn fake_git() -> FakeGit {
    FakeGit::default()
        .with_for_each_ref(Ok("origin/main\n".to_string()))
        .with_show_ref_verify(Ok(true))
        .with_rev_parse_commit(Ok(format!("{HEAD}\n")))
}

fn add_doc(store: &ArtifactStore, routes: &[&str], commit: Option<&str>) -> String {
    KnowledgeRepo::for_remote(store, REMOTE)
        .unwrap()
        .create_doc(
            user("knowledge_test"),
            NewDoc {
                title: "Posting entries".to_string(),
                body: "Entries post through `ledger::post`.".to_string(),
                routes: routes.iter().map(ToString::to_string).collect(),
                part: None,
                follows_part: false,
                source: KnowledgeSource::Setup,
                commit: commit.map(str::to_string),
            },
        )
        .unwrap()
        .value
}

fn flag(store: &ArtifactStore, id: &str, doc_id: &str, created_at: &str) {
    update_knowledge("northwind", "ledger", store, |artifact| {
        artifact.pending.push(PendingKnowledge {
            id: id.to_string(),
            doc_id: Some(doc_id.to_string()),
            kind: PendingKind::Content,
            body: Some("Entries post through `ledger::post_v2`.".to_string()),
            reason: format!("{id}: the post path moved"),
            from: ProposalFrom {
                trigger: ProposalTrigger::ReviewRun,
                run: Some("run-7".to_string()),
                pr: Some(419),
                finding_keys: Vec::new(),
                from_contributor: true,
                extra: serde_json::Map::new(),
            },
            created_at: created_at.to_string(),
            extra: serde_json::Map::new(),
        });
        Ok(())
    })
    .unwrap();
}

fn resolve(store: &ArtifactStore, git: &dyn Git, root: &str, sha: Option<&str>) -> wire::Knowledge {
    let head = HeadAt {
        root,
        sha,
        generation: 1,
    };
    knowledge_in(store, git, &KnowledgeFreshness::default(), REMOTE, &head)
}

#[test]
fn a_rewritten_route_reads_out_of_date_with_its_most_changed_file_and_flag() {
    let storage = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(storage.path());
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]);
    let stamp = commit(repo.path(), "src/post/entry.rs", &lines("post", 100));
    let head = commit(repo.path(), "src/post/entry.rs", &lines("rewritten", 100));
    let doc_id = add_doc(&store, &["src/post/**"], Some(&stamp));
    flag(&store, "p-old", &doc_id, "2026-12-01T10:00:00Z");
    flag(&store, "p-new", &doc_id, "2026-12-20T10:00:00Z");
    let root = repo.path().to_str().unwrap();

    let knowledge = resolve(&store, &CliGit, root, Some(&head));

    assert_eq!(knowledge.head.as_deref(), Some(head.as_str()));
    assert_eq!(knowledge.stale_threshold_pct, 30);
    let row = &knowledge.docs[0];
    assert_eq!(row.freshness, wire::Freshness::OutOfDate);
    assert_eq!(row.changed_pct, 100);
    assert_eq!(row.unknown_reason, None);
    assert_eq!(row.most_changed[0].path, "src/post/entry.rs");
    assert_eq!(row.source, wire::KnowledgeSource::Setup);
    let flag = row.last_flag.as_ref().unwrap();
    assert_eq!(flag.pending_id, "p-new");
    assert_eq!(flag.pr, Some(419));
    assert_eq!(knowledge.pending.len(), 2);
    assert!(knowledge.pending[0].from_contributor);
    assert_eq!(knowledge.pending[0].run.as_deref(), Some("run-7"));
}

#[test]
fn an_untouched_route_reads_current_and_no_head_reads_unknown() {
    let storage = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(storage.path());
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]);
    let stamp = commit(repo.path(), "src/post/entry.rs", &lines("post", 100));
    add_doc(&store, &["src/post/**"], Some(&stamp));
    let root = repo.path().to_str().unwrap();

    let current = resolve(&store, &CliGit, root, Some(&stamp));
    let headless = resolve(&store, &CliGit, root, None);

    assert_eq!(current.docs[0].freshness, wire::Freshness::Current);
    assert!(current.docs[0].last_flag.is_none());
    assert_eq!(headless.docs[0].freshness, wire::Freshness::Unknown);
    assert_eq!(headless.docs[0].unknown_reason.as_deref(), Some(NO_HEAD));
}

#[test]
fn a_damaged_file_reads_damaged_and_refuses_edits() {
    let storage = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(storage.path());
    let path = store.path(&knowledge_key("northwind", "ledger").unwrap());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"{ not json").unwrap();

    let knowledge = resolve(&store, &fake_git(), "/repos/ledger", Some(HEAD));
    let refused = apply_knowledge_edit_in(
        &store,
        &fake_git(),
        Some("/repos/ledger"),
        REMOTE,
        wire::KnowledgeEdit::Delete { id: "d-1".into() },
    )
    .unwrap_err();

    assert!(knowledge.damaged);
    assert!(knowledge.docs.is_empty());
    assert!(refused.is_damaged());
}

#[test]
fn each_edit_reaches_the_knowledge_service() {
    let storage = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(storage.path());
    let git = fake_git();
    let apply = |edit| apply_knowledge_edit_in(&store, &git, Some("/repos/ledger"), REMOTE, edit);

    apply(wire::KnowledgeEdit::Add {
        title: "Refunds".into(),
        body: "Refunds reverse a posting.".into(),
        routes: vec!["src/refund/**".into()],
    })
    .unwrap();
    let id = resolve(&store, &git, "/repos/ledger", None).docs[0]
        .id
        .clone();
    apply(wire::KnowledgeEdit::Edit {
        id: id.clone(),
        title: "Refunds".into(),
        body: "Refunds reverse a posting in full.".into(),
        routes: vec!["src/refund/**".into()],
    })
    .unwrap();
    apply(wire::KnowledgeEdit::MarkChecked { id: id.clone() }).unwrap();
    apply(wire::KnowledgeEdit::SetThreshold { pct: 45 }).unwrap();
    flag(&store, "p-1", &id, "2026-12-20T10:00:00Z");
    apply(wire::KnowledgeEdit::Reject {
        pending_id: "p-1".into(),
    })
    .unwrap();

    let knowledge = resolve(&store, &git, "/repos/ledger", None);
    let row = &knowledge.docs[0];
    assert_eq!(row.source, wire::KnowledgeSource::User);
    assert_eq!(row.body, "Refunds reverse a posting in full.");
    assert!(row.edited);
    assert_eq!(row.commit.as_deref(), Some(HEAD));
    assert_eq!(knowledge.stale_threshold_pct, 45);
    assert!(knowledge.pending.is_empty());

    apply(wire::KnowledgeEdit::Delete { id }).unwrap();
    assert!(resolve(&store, &git, "/repos/ledger", None).docs.is_empty());
}

#[test]
fn a_check_with_no_open_checkout_and_following_a_part_are_refused() {
    let storage = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(storage.path());
    let git = fake_git();
    let id = add_doc(&store, &["src/post/**"], None);

    let unchecked = apply_knowledge_edit_in(
        &store,
        &git,
        None,
        REMOTE,
        wire::KnowledgeEdit::MarkChecked { id: id.clone() },
    );
    let follow = apply_knowledge_edit_in(
        &store,
        &git,
        Some("/repos/ledger"),
        REMOTE,
        wire::KnowledgeEdit::FollowPart { id },
    );

    assert!(matches!(unchecked, Err(KnowledgeEditError::NoHead(_))));
    assert!(matches!(follow, Err(KnowledgeEditError::Refused(_))));
}
