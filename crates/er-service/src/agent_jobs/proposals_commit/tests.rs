use super::*;
use crate::activity::tests::entries;
use er_core::knowledge::{KnowledgeDoc, KnowledgeSource, PendingKind};
use er_core::memory::MemoryKind;
use er_git::FakeGit;
use er_github::FakeGitHub;
use er_store::kinds::knowledge::update_knowledge;
use std::path::Path;

const OWNER: &str = "northwind";
const REPO: &str = "ledger";
const REMOTE: &str = "northwind/ledger";
const ROOT: &str = "/repos/ledger";
const HEAD: &str = "89abcdef0123456789abcdef0123456789abcdef";
const STAMP: &str = "0123456789abcdef0123456789abcdef01234567";
const DOC: &str = "doc-posting";
const DIFF: &str = "diff --git a/src/api/routes.rs b/src/api/routes.rs\n--- a/src/api/routes.rs\n+++ b/src/api/routes.rs\n@@ -1 +1 @@\n-old\n+new\n";

fn key() -> String {
    er_core::identity::no_repeat_key("src/ledger/post.rs", "Float amount in a transfer")
}

fn evidence() -> BTreeSet<String> {
    BTreeSet::from([key()])
}

fn seed_doc(store: &ArtifactStore, routes: &[&str]) {
    update_knowledge(OWNER, REPO, store, |artifact| {
        artifact.docs.push(KnowledgeDoc {
            id: DOC.to_string(),
            title: "Posting a transfer".to_string(),
            body: "Transfers post through the ledger.".to_string(),
            routes: routes.iter().map(ToString::to_string).collect(),
            part: None,
            commit: Some(STAMP.to_string()),
            checked_at: "2026-12-01T00:00:00Z".to_string(),
            source: KnowledgeSource::User,
            edited: false,
            follows_part: false,
            extra: serde_json::Map::new(),
        });
        Ok(())
    })
    .unwrap();
}

fn stage(dir: &Path, proposals: &str) -> String {
    std::fs::write(dir.join(PROPOSALS_FILE), proposals).unwrap();
    dir.to_string_lossy().into_owned()
}

fn verify_only() -> String {
    serde_json::json!({"knowledge": [{"doc_id": DOC, "verify": true}]}).to_string()
}

fn every_kind() -> String {
    serde_json::json!({
        "memory": [{
            "text": "Ledger amounts are integer cents; a float amount is a bug",
            "kind": "check",
            "scope": "src/ledger/**",
            "evidence": [key()]
        }],
        "knowledge": [
            {"doc_id": DOC, "verify": true},
            {
                "doc_id": DOC,
                "section": "Posting a transfer",
                "body": "Transfers post through the journal first.",
                "reason": "Posting now writes the journal first",
                "evidence": [key()]
            },
            {
                "body": "# Refunds\nRefunds reverse a posted transfer.",
                "reason": "No doc covers refunds"
            }
        ]
    })
    .to_string()
}

fn own_git() -> FakeGit {
    FakeGit::default()
        .with_for_each_ref(Ok("origin/main\n".to_string()))
        .with_show_ref_verify(Ok(true))
        .with_rev_parse_commit(Ok(format!("{HEAD}\n")))
        .with_merge_base(Ok(format!("{HEAD}\n")))
        .with_is_ancestor(Ok(true))
}

fn summary(author: &str) -> er_github::PrSummary {
    er_github::PrSummary {
        number: 7,
        title: "Post transfers through the journal".into(),
        head_ref: "feat/journal".into(),
        base_ref: "main".into(),
        head_oid: HEAD.into(),
        updated_at: "2026-12-20T10:00:00Z".into(),
        state: "OPEN".into(),
        is_draft: false,
        author: author.into(),
        assignees: Vec::new(),
        requested_reviewers: Vec::new(),
        review_decision: None,
        merged_at: None,
        latest_reviews: Vec::new(),
    }
}

fn github(author: &str) -> FakeGitHub {
    FakeGitHub::default()
        .with_current_login(Ok(Some("ana-northwind".to_string())))
        .with_pr_summary(Ok(summary(author)))
}

fn commit(
    store: &ArtifactStore,
    git: &dyn Git,
    github: &dyn GitHub,
    pr: Option<u64>,
    staging: &str,
) -> ProposalsCommitted {
    commit_suggesting(store, git, github, pr, staging, false)
}

fn commit_suggesting(
    store: &ArtifactStore,
    git: &dyn Git,
    github: &dyn GitHub,
    pr: Option<u64>,
    staging: &str,
    suggest_flagged: bool,
) -> ProposalsCommitted {
    let evidence = evidence();
    commit_proposals(
        &ProposalRun {
            store,
            git,
            github,
            repo_root: ROOT,
            work_dir: ROOT,
            remote_repo: Some(REMOTE),
            pr,
            flow: "review",
            label: "review",
            diff: Some(DIFF),
            evidence: &evidence,
            suggest_flagged,
        },
        staging,
    )
}

fn local(store: &ArtifactStore, staging: &str) -> ProposalsCommitted {
    commit(
        store,
        &FakeGit::default(),
        &FakeGitHub::default(),
        None,
        staging,
    )
}

fn knowledge(store: &ArtifactStore) -> KnowledgeArtifact {
    KnowledgeRepo::new(store, OWNER, REPO).read().unwrap()
}

fn memory(store: &ArtifactStore) -> Vec<MemoryEntry> {
    crate::headless::repo_memory::memory_entries(store, OWNER, REPO).unwrap()
}

fn results(store: &ArtifactStore) -> Vec<(String, ActivityResult)> {
    entries(store, OWNER, REPO)
        .into_iter()
        .map(|entry| (entry.change.kind, entry.result))
        .collect()
}

fn waiting(kind: &str) -> (String, ActivityResult) {
    (kind.to_string(), ActivityResult::Waiting)
}

#[test]
fn a_valid_staged_dir_queues_every_item_and_journals_each_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    seed_doc(&store, &["src/ledger/**"]);
    let staging = stage(dir.path(), &every_kind());

    let committed = local(&store, &staging);

    assert!(committed.notices.is_empty(), "{:?}", committed.notices);
    assert!(committed.checked.is_empty());
    let held = memory(&store);
    assert_eq!(held.len(), 1);
    let entry = &held[0];
    assert_eq!(committed.memory, std::slice::from_ref(&entry.id));
    assert!(!entry.enabled && entry.proposed_by_agent());
    assert_eq!(entry.kind, Some(MemoryKind::Check));
    assert_eq!(entry.scope.as_deref(), Some("src/ledger/**"));
    let provenance = entry.proposal.as_ref().unwrap();
    assert_eq!(provenance.flow, "review");
    assert_eq!(provenance.pr, None);
    assert!(provenance.from_contributor);
    assert_eq!(provenance.finding_keys, [key()]);
    let artifact = knowledge(&store);
    let kinds: Vec<PendingKind> = artifact
        .pending
        .iter()
        .map(|item| item.kind.clone())
        .collect();
    assert_eq!(
        kinds,
        [
            PendingKind::Verify,
            PendingKind::Content,
            PendingKind::NewDoc
        ]
    );
    let pending: Vec<String> = artifact
        .pending
        .iter()
        .map(|item| item.id.clone())
        .collect();
    assert_eq!(committed.pending, pending);
    assert!(artifact.pending.iter().all(|item| {
        item.from.trigger == ProposalTrigger::ReviewRun && item.from.from_contributor
    }));
    assert_eq!(artifact.pending[1].from.finding_keys, [key()]);
    assert_eq!(artifact.doc(DOC).unwrap().commit.as_deref(), Some(STAMP));
    assert_eq!(
        results(&store),
        [
            waiting(MEMORY_KIND),
            waiting("knowledge_proposed"),
            waiting("knowledge_proposed"),
            waiting("knowledge_proposed"),
        ]
    );
    let journal = entries(&store, OWNER, REPO);
    let runs: BTreeSet<String> = journal
        .iter()
        .map(|entry| format!("{:?}", entry.trigger))
        .collect();
    assert_eq!(runs.len(), 1, "one run triggered every entry: {runs:?}");
    assert!(matches!(
        &journal[0].trigger,
        ActivityTrigger::ReviewRun { pr: None, flow, .. } if flow == "review"
    ));
}

#[test]
fn no_file_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    let staging = dir.path().to_string_lossy().into_owned();

    let committed = local(&store, &staging);

    assert_eq!(committed, ProposalsCommitted::default());
    assert!(entries(&store, OWNER, REPO).is_empty());
}

#[test]
fn an_invalid_file_tells_a_notice_and_journals_one_invalid_entry() {
    for raw in ["{ not json", "[]", r#"{"memory": "one"}"#] {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtifactStore::new(dir.path().join("store"));
        let staging = stage(dir.path(), raw);

        let committed = local(&store, &staging);

        assert_eq!(committed.notices.len(), 1, "{raw}: {:?}", committed.notices);
        assert!(committed.notices[0].contains(PROPOSALS_FILE));
        assert!(committed.memory.is_empty() && committed.pending.is_empty());
        assert_eq!(
            results(&store),
            [(INVALID_KIND.to_string(), ActivityResult::Invalid)],
            "{raw}"
        );
        assert!(memory(&store).is_empty());
        assert!(knowledge(&store).pending.is_empty());
    }
}

#[test]
fn an_item_without_evidence_from_this_run_is_left_out_with_a_notice() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    let raw = serde_json::json!({
        "memory": [{"text": "Refunds are always manual", "evidence": ["deadbeef"]}]
    })
    .to_string();
    let staging = stage(dir.path(), &raw);

    let committed = local(&store, &staging);

    assert_eq!(committed.notices.len(), 1, "{:?}", committed.notices);
    assert!(memory(&store).is_empty());
    assert!(entries(&store, OWNER, REPO).is_empty());
}

#[test]
fn a_contributor_prs_verification_waits() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    seed_doc(&store, &["src/ledger/**"]);
    let staging = stage(dir.path(), &verify_only());

    let committed = commit(
        &store,
        &own_git(),
        &github("contributor-fork"),
        Some(7),
        &staging,
    );

    assert!(committed.checked.is_empty());
    let artifact = knowledge(&store);
    assert_eq!(artifact.doc(DOC).unwrap().commit.as_deref(), Some(STAMP));
    assert_eq!(artifact.pending.len(), 1);
    assert_eq!(artifact.pending[0].kind, PendingKind::Verify);
    assert_eq!(artifact.pending[0].from.pr, Some(7));
    assert!(artifact.pending[0].from.from_contributor);
    assert_eq!(results(&store), [waiting("knowledge_proposed")]);
}

#[test]
fn an_own_prs_verification_of_untouched_routes_restamps_to_the_merge_base() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    seed_doc(&store, &["src/ledger/**"]);
    let staging = stage(dir.path(), &verify_only());

    let committed = commit(
        &store,
        &own_git(),
        &github("Ana-Northwind"),
        Some(7),
        &staging,
    );

    assert!(committed.notices.is_empty(), "{:?}", committed.notices);
    assert_eq!(committed.checked, [DOC.to_string()]);
    let artifact = knowledge(&store);
    assert_eq!(artifact.doc(DOC).unwrap().commit.as_deref(), Some(HEAD));
    assert!(artifact.pending.is_empty());
    assert_eq!(
        results(&store),
        [(CHECKED_KIND.to_string(), ActivityResult::Applied)]
    );
    assert!(matches!(
        &entries(&store, OWNER, REPO)[0].trigger,
        ActivityTrigger::ReviewRun { pr: Some(7), .. }
    ));
}

#[test]
fn an_own_prs_verification_waits_when_the_diff_touches_a_route() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    seed_doc(&store, &["src/api/**"]);
    let staging = stage(dir.path(), &verify_only());

    let committed = commit(
        &store,
        &own_git(),
        &github("ana-northwind"),
        Some(7),
        &staging,
    );

    assert!(committed.checked.is_empty());
    let artifact = knowledge(&store);
    assert_eq!(artifact.doc(DOC).unwrap().commit.as_deref(), Some(STAMP));
    assert_eq!(artifact.pending.len(), 1);
    assert!(!artifact.pending[0].from.from_contributor);
}

#[test]
fn an_own_pr_checked_out_at_another_head_waits() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    seed_doc(&store, &["src/ledger/**"]);
    let staging = stage(dir.path(), &verify_only());
    let elsewhere = own_git().with_rev_parse_commit(Ok(format!("{STAMP}\n")));

    let committed = commit(
        &store,
        &elsewhere,
        &github("ana-northwind"),
        Some(7),
        &staging,
    );

    assert!(committed.checked.is_empty());
    assert_eq!(knowledge(&store).pending.len(), 1);
}

#[test]
fn a_memory_repeat_is_refused_and_the_knowledge_items_still_queue() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    seed_doc(&store, &["src/ledger/**"]);
    let first = stage(dir.path(), &every_kind());
    local(&store, &first);
    let before = entries(&store, OWNER, REPO).len();
    let again = serde_json::json!({
        "memory": [{
            "text": "Ledger amounts are integer cents; a float amount is a bug",
            "evidence": [key()]
        }],
        "knowledge": [{
            "body": "# Payouts\nPayouts settle nightly.",
            "reason": "No doc covers payouts"
        }]
    })
    .to_string();
    let staging = stage(dir.path(), &again);

    let committed = local(&store, &staging);

    assert_eq!(committed.notices.len(), 1, "{:?}", committed.notices);
    assert!(committed.notices[0].contains("memory"));
    assert!(committed.memory.is_empty());
    assert_eq!(committed.pending.len(), 1);
    assert_eq!(memory(&store).len(), 1);
    assert_eq!(entries(&store, OWNER, REPO).len(), before + 1);
}

#[test]
fn no_repo_lock_is_taken_while_the_bucket_lock_is_held() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    let bucket = dir.path().join("bucket");
    std::fs::create_dir_all(&bucket).unwrap();
    let staging = stage(dir.path(), &every_kind());
    let guard = store
        .lock_scope(
            &er_store::Scope::dir(&bucket).unwrap(),
            er_store::DEFAULT_LOCK_TIMEOUT,
        )
        .unwrap();

    let refused = local(&store, &staging);

    assert!(refused.memory.is_empty() && refused.pending.is_empty());
    assert!(!refused.notices.is_empty());
    drop(guard);
    assert!(memory(&store).is_empty());
    assert!(entries(&store, OWNER, REPO).is_empty());

    let committed = local(&store, &staging);

    assert_eq!(committed.memory.len(), 1);
    assert_eq!(committed.pending.len(), 1);
}

#[test]
fn a_repo_without_a_github_remote_keeps_nothing_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    let staging = stage(dir.path(), &every_kind());
    let evidence = evidence();
    let git = FakeGit::default().with_remote_url(Ok("/srv/git/ledger.git".to_string()));

    let committed = commit_proposals(
        &ProposalRun {
            store: &store,
            git: &git,
            github: &FakeGitHub::default(),
            repo_root: ROOT,
            work_dir: ROOT,
            remote_repo: None,
            pr: None,
            flow: "review",
            label: "review",
            diff: Some(DIFF),
            evidence: &evidence,
            suggest_flagged: false,
        },
        &staging,
    );

    assert_eq!(committed.notices.len(), 1, "{:?}", committed.notices);
    assert!(memory(&store).is_empty());
}

fn flagged(store: &ArtifactStore, staging: &str, suggest: bool) -> Vec<ActivityEntry> {
    commit_suggesting(
        store,
        &FakeGit::default(),
        &FakeGitHub::default(),
        None,
        staging,
        suggest,
    );
    entries(store, OWNER, REPO)
        .into_iter()
        .filter(|entry| entry.change.kind == crate::knowledge::suggest::REFRESH_OFFERED)
        .collect()
}

#[test]
fn a_review_flagging_a_doc_suggests_its_refresh_from_the_watcher() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    seed_doc(&store, &["src/ledger/**"]);
    let staging = stage(dir.path(), &every_kind());

    let suggested = flagged(&store, &staging, true);

    let content = knowledge(&store)
        .pending
        .into_iter()
        .find(|item| item.kind == PendingKind::Content)
        .unwrap();
    assert_eq!(suggested.len(), 1, "{suggested:#?}");
    assert_eq!(suggested[0].change.subjects, [DOC.to_string(), content.id]);
    assert_eq!(suggested[0].area, ActivityArea::Knowledge);
    assert_eq!(suggested[0].result, ActivityResult::Waiting);
    assert!(matches!(
        &suggested[0].trigger,
        ActivityTrigger::Watcher { reason } if reason == crate::knowledge::suggest::FLAGGED
    ));
}

#[test]
fn with_the_flagged_toggle_off_a_review_flag_suggests_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path().join("store"));
    seed_doc(&store, &["src/ledger/**"]);
    let staging = stage(dir.path(), &every_kind());

    assert!(flagged(&store, &staging, false).is_empty());
    assert_eq!(knowledge(&store).pending.len(), 3);
}
