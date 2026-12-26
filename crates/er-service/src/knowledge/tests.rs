use super::*;
use crate::activity::tests::{entries, only_entry};
use er_core::knowledge::ProposalFrom;
use er_core::knowledge::ProposalTrigger;
use er_git::FakeGit;
use er_store::kinds::knowledge::{knowledge_key, update_knowledge};

const OWNER: &str = "northwind";
const REPO: &str = "ledger";
const ROOT: &str = "/repos/ledger";
const HEAD: &str = "89abcdef0123456789abcdef0123456789abcdef";
const STAMP: &str = "0123456789abcdef0123456789abcdef01234567";

fn git() -> FakeGit {
    FakeGit::default()
        .with_for_each_ref(Ok("origin/main\n".to_string()))
        .with_show_ref_verify(Ok(true))
        .with_rev_parse_commit(Ok(format!("{HEAD}\n")))
}

fn user() -> ActivityTrigger {
    crate::activity::user("knowledge_test")
}

fn new_doc(title: &str, routes: &[&str], source: KnowledgeSource) -> NewDoc {
    NewDoc {
        title: title.to_string(),
        body: format!("{title} live under these routes."),
        routes: routes.iter().map(ToString::to_string).collect(),
        part: None,
        follows_part: false,
        source,
        commit: Some(STAMP.to_string()),
    }
}

fn pending(
    id: &str,
    doc_id: Option<&str>,
    kind: PendingKind,
    body: Option<&str>,
) -> PendingKnowledge {
    PendingKnowledge {
        id: id.to_string(),
        doc_id: doc_id.map(str::to_string),
        kind,
        body: body.map(str::to_string),
        reason: "The posting path moved".to_string(),
        from: ProposalFrom {
            trigger: ProposalTrigger::ReviewRun,
            run: Some("run-1".to_string()),
            pr: Some(42),
            finding_keys: Vec::new(),
            from_contributor: false,
            extra: serde_json::Map::new(),
        },
        created_at: "2026-12-20T10:00:00Z".to_string(),
        extra: serde_json::Map::new(),
    }
}

fn queue(store: &ArtifactStore, item: PendingKnowledge) {
    update_knowledge(OWNER, REPO, store, |artifact| {
        artifact.pending.push(item);
        Ok(())
    })
    .unwrap();
}

fn damage(store: &ArtifactStore) {
    let path = store.path(&knowledge_key(OWNER, REPO).unwrap());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        b"{ \"kind\": \"knowledge\", \"version\": 1, \"payload\": [",
    )
    .unwrap();
}

fn kinds(store: &ArtifactStore) -> Vec<String> {
    entries(store, OWNER, REPO)
        .into_iter()
        .map(|entry| entry.change.kind)
        .collect()
}

#[test]
fn the_most_specific_route_owns_a_path() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let home = KnowledgeRepo::new(&store, OWNER, REPO);
    let broad = home
        .create_doc(
            user(),
            new_doc("Crates", &["crates/**"], KnowledgeSource::User),
        )
        .unwrap()
        .value;
    let narrow = home
        .create_doc(
            user(),
            new_doc("Posting", &["crates/ledger/post/**"], KnowledgeSource::User),
        )
        .unwrap()
        .value;
    let paths = [
        "crates/ledger/post/entry.rs",
        "crates/ledger/post/entry.rs",
        "crates/api/route.rs",
        "README.md",
    ]
    .map(String::from);

    let routed = home.docs_for_paths(&paths).unwrap();

    let shape: Vec<(&str, Vec<&str>)> = routed
        .iter()
        .map(|r| {
            (
                r.doc.id.as_str(),
                r.paths.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (broad.as_str(), vec!["crates/api/route.rs"]),
            (narrow.as_str(), vec!["crates/ledger/post/entry.rs"]),
        ]
    );
    assert_eq!(
        kinds(&store),
        ["knowledge_doc_added", "knowledge_doc_added"]
    );
}

#[test]
fn no_file_routes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let home = KnowledgeRepo::new(&store, OWNER, REPO);
    assert_eq!(home.docs_for_paths(&["a.rs".to_string()]).unwrap(), []);
}

#[test]
fn editing_a_setup_doc_makes_it_edited_and_a_same_edit_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let home = KnowledgeRepo::new(&store, OWNER, REPO);
    let id = home
        .create_doc(
            crate::activity::setup_run("setup-1"),
            new_doc("Posting", &["crates/ledger/**"], KnowledgeSource::Setup),
        )
        .unwrap()
        .value;
    assert!(!home.read().unwrap().doc(&id).unwrap().edited);
    let edit = DocEdit {
        title: "Posting entries".to_string(),
        body: "Entries post through `ledger::post`.".to_string(),
        routes: vec!["crates/ledger/post/**".to_string()],
    };

    let wrote = home.edit_doc(user(), &id, edit.clone()).unwrap();
    let again = home.edit_doc(user(), &id, edit).unwrap();

    assert!(wrote.value);
    assert!(!again.value);
    let doc = home.read().unwrap().doc(&id).cloned().unwrap();
    assert!(doc.edited);
    assert_eq!(doc.source, KnowledgeSource::Setup);
    assert_eq!(doc.title, "Posting entries");
    assert_eq!(doc.routes, ["crates/ledger/post/**"]);
    let held = entries(&store, OWNER, REPO);
    assert_eq!(held.len(), 2);
    assert_eq!(held[1].change.kind, "knowledge_doc_edited");
    assert_eq!(held[1].change.subjects, [id]);
    assert_eq!(held[1].area, ActivityArea::Knowledge);
    assert_eq!(held[1].trigger, user());
    assert_eq!(held[1].result, ActivityResult::Applied);
}

#[test]
fn a_bad_route_or_a_missing_doc_is_refused_and_journals_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let home = KnowledgeRepo::new(&store, OWNER, REPO);
    let bad = home.create_doc(
        user(),
        new_doc("Bad", &["crates/{ledger"], KnowledgeSource::User),
    );
    assert!(matches!(
        bad,
        Err(KnowledgeEditError::Store(KnowledgeStoreError::Invalid(_)))
    ));
    assert!(matches!(
        home.delete_doc(user(), "doc-none"),
        Err(KnowledgeEditError::NoDoc(_))
    ));
    assert!(entries(&store, OWNER, REPO).is_empty());
}

#[test]
fn delete_drops_the_doc_and_its_pending_changes() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let home = KnowledgeRepo::new(&store, OWNER, REPO);
    let id = home
        .create_doc(
            user(),
            new_doc("Posting", &["crates/**"], KnowledgeSource::User),
        )
        .unwrap()
        .value;
    queue(&store, pending("p-1", Some(&id), PendingKind::Verify, None));

    assert!(home.delete_doc(user(), &id).unwrap().value);

    let held = home.read().unwrap();
    assert!(held.docs.is_empty());
    assert!(held.pending.is_empty());
    assert_eq!(
        kinds(&store),
        ["knowledge_doc_added", "knowledge_doc_deleted"]
    );
}

#[test]
fn mark_checked_restamps_to_the_default_branch_head() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let home = KnowledgeRepo::new(&store, OWNER, REPO);
    let id = home
        .create_doc(
            user(),
            new_doc("Posting", &["crates/**"], KnowledgeSource::User),
        )
        .unwrap()
        .value;
    let git = git();

    let stamped = home.mark_checked(user(), &git, ROOT, &id).unwrap();

    assert_eq!(stamped.value, HEAD);
    assert_eq!(
        home.read().unwrap().doc(&id).unwrap().commit.as_deref(),
        Some(HEAD)
    );
    assert!(git
        .calls()
        .iter()
        .any(|call| call.contains("rev_parse_commit") && call.contains("\"main\"")));
    assert_eq!(kinds(&store).last().unwrap(), "knowledge_doc_checked");
}

#[test]
fn the_threshold_is_bounded_and_an_unchanged_one_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let home = KnowledgeRepo::new(&store, OWNER, REPO);

    assert!(home.set_threshold(user(), 45).unwrap().value);
    assert!(!home.set_threshold(user(), 45).unwrap().value);
    assert!(matches!(
        home.set_threshold(user(), 0),
        Err(KnowledgeEditError::Store(KnowledgeStoreError::Invalid(_)))
    ));

    assert_eq!(home.read().unwrap().settings.stale_threshold_pct, 45);
    let entry = only_entry(&store, OWNER, REPO);
    assert_eq!(entry.change.kind, "knowledge_threshold_set");
    assert_eq!(entry.change.subjects, [SETTINGS_SUBJECT]);
}

#[test]
fn reject_journals_rejected_and_leaves_the_doc_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let home = KnowledgeRepo::new(&store, OWNER, REPO);
    let id = home
        .create_doc(
            user(),
            new_doc("Posting", &["crates/**"], KnowledgeSource::User),
        )
        .unwrap()
        .value;
    let before = home.read().unwrap().doc(&id).cloned();
    queue(
        &store,
        pending(
            "p-1",
            Some(&id),
            PendingKind::Content,
            Some("Posting is now async."),
        ),
    );

    assert!(home.reject_pending(user(), "p-1").unwrap().value);

    let held = home.read().unwrap();
    assert!(held.pending.is_empty());
    assert_eq!(held.doc(&id).cloned(), before);
    let last = entries(&store, OWNER, REPO).pop().unwrap();
    assert_eq!(last.change.kind, "knowledge_pending_rejected");
    assert_eq!(last.change.subjects, ["p-1".to_string(), id]);
    assert_eq!(last.result, ActivityResult::Rejected);
    assert!(matches!(
        home.reject_pending(user(), "p-1"),
        Err(KnowledgeEditError::NoPending(_))
    ));
}

#[test]
fn keeping_a_change_applies_it_by_kind() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let home = KnowledgeRepo::new(&store, OWNER, REPO);
    let git = git();
    let id = home
        .create_doc(
            user(),
            new_doc("Posting", &["crates/**"], KnowledgeSource::Setup),
        )
        .unwrap()
        .value;
    queue(
        &store,
        pending("p-verify", Some(&id), PendingKind::Verify, None),
    );
    queue(
        &store,
        pending(
            "p-content",
            Some(&id),
            PendingKind::Content,
            Some("Posting is async."),
        ),
    );
    queue(
        &store,
        pending(
            "p-new",
            None,
            PendingKind::NewDoc,
            Some("# Ledger sums\n\nSums are bounded."),
        ),
    );

    home.accept_pending(user(), &git, Some(ROOT), "p-verify", None)
        .unwrap();
    home.accept_pending(
        user(),
        &git,
        Some(ROOT),
        "p-content",
        Some("Posting is async now.".to_string()),
    )
    .unwrap();
    let added = home
        .accept_pending(user(), &git, Some(ROOT), "p-new", None)
        .unwrap()
        .value;

    let held = home.read().unwrap();
    assert!(held.pending.is_empty());
    let doc = held.doc(&id).unwrap();
    assert_eq!(doc.commit.as_deref(), Some(HEAD));
    assert_eq!(doc.body, "Posting is async now.");
    assert!(doc.edited);
    let new = held.doc(&added).unwrap();
    assert_eq!(new.title, "Ledger sums");
    assert_eq!(new.source, KnowledgeSource::Agent);
    assert_eq!(new.commit.as_deref(), Some(HEAD));
    let results: Vec<ActivityResult> = entries(&store, OWNER, REPO)
        .into_iter()
        .skip(1)
        .map(|entry| entry.result)
        .collect();
    assert_eq!(
        results,
        [
            ActivityResult::Kept,
            ActivityResult::KeptAfterEdit,
            ActivityResult::Kept
        ]
    );
}

#[test]
fn a_verification_carries_no_text_to_edit() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let home = KnowledgeRepo::new(&store, OWNER, REPO);
    let id = home
        .create_doc(
            user(),
            new_doc("Posting", &["crates/**"], KnowledgeSource::User),
        )
        .unwrap()
        .value;
    queue(&store, pending("p-1", Some(&id), PendingKind::Verify, None));

    let kept = home.accept_pending(user(), &git(), Some(ROOT), "p-1", Some("x".to_string()));

    assert!(matches!(kept, Err(KnowledgeEditError::Refused(_))));
    assert_eq!(home.read().unwrap().pending.len(), 1);
}

#[test]
fn keeping_without_a_checkout_refuses_only_what_needs_a_head() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let home = KnowledgeRepo::new(&store, OWNER, REPO);
    let id = home
        .create_doc(
            user(),
            new_doc("Posting", &["crates/**"], KnowledgeSource::User),
        )
        .unwrap()
        .value;
    queue(
        &store,
        pending("p-verify", Some(&id), PendingKind::Verify, None),
    );
    queue(
        &store,
        pending(
            "p-content",
            Some(&id),
            PendingKind::Content,
            Some("New text."),
        ),
    );

    let verify = home.accept_pending(user(), &git(), None, "p-verify", None);
    let content = home.accept_pending(user(), &git(), None, "p-content", None);

    let Err(KnowledgeEditError::NoHead(reason)) = verify else {
        panic!("expected NoHead, got {verify:?}");
    };
    assert_eq!(reason, format!("no checkout of {OWNER}/{REPO} is open"));
    content.unwrap();
    assert_eq!(home.read().unwrap().pending.len(), 1);
}

#[test]
fn a_damaged_file_refuses_every_function_with_a_typed_error() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    damage(&store);
    let home = KnowledgeRepo::new(&store, OWNER, REPO);
    let git = git();
    let edit = DocEdit {
        title: "Posting".to_string(),
        body: "Body".to_string(),
        routes: Vec::new(),
    };

    let refusals = [
        home.create_doc(
            user(),
            new_doc("Posting", &["crates/**"], KnowledgeSource::User),
        )
        .map(|_| ()),
        home.edit_doc(user(), "doc-1", edit).map(|_| ()),
        home.delete_doc(user(), "doc-1").map(|_| ()),
        home.mark_checked(user(), &git, ROOT, "doc-1").map(|_| ()),
        home.set_threshold(user(), 40).map(|_| ()),
        home.accept_pending(user(), &git, Some(ROOT), "p-1", None)
            .map(|_| ()),
        home.reject_pending(user(), "p-1").map(|_| ()),
        home.docs_for_paths(&["crates/a.rs".to_string()])
            .map(|_| ()),
        home.read().map(|_| ()),
    ];

    for (index, refused) in refusals.into_iter().enumerate() {
        let error = refused.expect_err(&format!("function {index} wrote over damage"));
        assert!(error.is_damaged(), "function {index}: {error}");
        assert!(matches!(
            error,
            KnowledgeEditError::Store(KnowledgeStoreError::Unreadable(_))
        ));
    }
    assert!(git.calls().is_empty(), "{:?}", git.calls());
    assert!(entries(&store, OWNER, REPO).is_empty());
    let bytes = std::fs::read(store.path(&knowledge_key(OWNER, REPO).unwrap())).unwrap();
    assert!(bytes.ends_with(b"["));
}

#[test]
fn a_remote_that_is_not_github_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    assert!(matches!(
        KnowledgeRepo::for_remote(&store, "not a remote"),
        Err(KnowledgeEditError::NotGithub(_))
    ));
    assert!(KnowledgeRepo::for_remote(&store, "northwind/ledger").is_ok());
}
