use super::*;
use er_core::dispositions::FindingDispositions;
use er_core::memory::MemorySource;
use er_core::memory_condense::{
    CondenseProposal, MEMORY_CONDENSE_JSON_BEGIN, MEMORY_CONDENSE_JSON_END,
};
use er_store::kinds::memory::update_memory;
use er_store::{ArtifactKey, Scope, Slug};

const OWNER: &str = "northwind";
const REPO: &str = "ledger";
const REPEAT_KEY: &str = "rk-overflow";

fn seed(store: &ArtifactStore) {
    seed_prs(store, &[3, 5, 8]);
}

pub(crate) fn seed_prs(store: &ArtifactStore, numbers: &[u64]) {
    let slug = Slug::new(&er_core::slug::repo_storage_slug(OWNER, REPO)).unwrap();
    let now = er_core::clock::now_rfc3339();
    for &number in numbers {
        let held: FindingDispositions = serde_json::from_value(serde_json::json!({
            "dispositions": [{
                "key": format!("k{number}"), "repeat_key": REPEAT_KEY, "finding_id": "f1",
                "file": "src/ledger.rs", "title": "Unchecked overflow", "kind": "wrong",
                "reason": "sums are bounded", "lens": "correctness", "category": "arithmetic",
                "diff_hash": "h", "recorded_at": now,
            }]
        }))
        .unwrap();
        let key = ArtifactKey::<FindingDispositions>::new(
            Scope::Pr {
                repo: slug.clone(),
                number,
            },
            (),
        )
        .unwrap();
        store.write(&key, &held).unwrap();
    }
}

fn proposal(key: &str, text: &str) -> CondenseProposal {
    CondenseProposal {
        repeat_key: key.to_string(),
        text: text.to_string(),
    }
}

#[test]
fn a_valid_proposal_is_written_disabled_and_a_rerun_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed(&store);
    assert_eq!(
        condense_input(&store, OWNER, REPO, &Authors::default()).len(),
        1
    );

    let first = commit_proposals(
        vec![
            proposal(REPEAT_KEY, "Do not flag overflow in ledger sums."),
            proposal("rk-invented", "Never flag anything."),
        ],
        OWNER,
        REPO,
        &store,
        &Authors::default(),
    )
    .unwrap();
    assert_eq!(
        first,
        CondenseCommit {
            written: 1,
            dropped: 1,
            missed: None,
        }
    );
    let memory = er_store::kinds::memory::load_memory(OWNER, REPO, &store).unwrap();
    assert_eq!(memory.entries.len(), 1);
    let entry = &memory.entries[0];
    assert_eq!(entry.source, MemorySource::Learned);
    assert!(!entry.enabled);
    assert_eq!(entry.evidence.len(), 3);

    let again = commit_proposals(
        vec![proposal(REPEAT_KEY, "Do not flag overflow in ledger sums.")],
        OWNER,
        REPO,
        &store,
        &Authors::default(),
    )
    .unwrap();
    assert_eq!(again.written, 0);
}

#[test]
fn an_enabled_entry_is_not_rewritten_by_a_later_run() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed(&store);
    commit_proposals(
        vec![proposal(REPEAT_KEY, "first")],
        OWNER,
        REPO,
        &store,
        &Authors::default(),
    )
    .unwrap();
    update_memory(OWNER, REPO, &store, |entries| entries[0].enabled = true).unwrap();
    let later = commit_proposals(
        vec![proposal(REPEAT_KEY, "rewritten")],
        OWNER,
        REPO,
        &store,
        &Authors::default(),
    )
    .unwrap();
    assert_eq!(later.written, 0);
    let memory = er_store::kinds::memory::load_memory(OWNER, REPO, &store).unwrap();
    assert_eq!(memory.entries[0].text, "first");
    assert!(memory.entries[0].enabled);
}

#[test]
fn a_reply_without_a_valid_block_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed(&store);
    let git = er_git::CliGit;
    let bad = format!("{MEMORY_CONDENSE_JSON_BEGIN}{{not json}}{MEMORY_CONDENSE_JSON_END}");
    assert!(commit_from_reply(
        &bad,
        &git,
        "/nowhere",
        Some("northwind/ledger"),
        &store,
        &Authors::default()
    )
    .is_err());
    assert!(er_store::kinds::memory::load_memory(OWNER, REPO, &store).is_none());
}

#[test]
fn the_repo_comes_from_the_remote_first() {
    let git = er_git::CliGit;
    assert_eq!(
        condense_repo(&git, "/nowhere", Some("northwind/ledger")),
        Some(("northwind".to_string(), "ledger".to_string()))
    );
}

fn memory_text(store: &ArtifactStore) -> String {
    er_store::kinds::memory::load_memory(OWNER, REPO, store)
        .unwrap()
        .entries[0]
        .text
        .clone()
}

#[test]
fn the_job_rewords_the_rule_entry_and_a_later_rule_change_restores_the_template() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed(&store);
    let created = crate::memory_rule::run(&store, OWNER, REPO).unwrap();
    assert_eq!(created.created.len(), 1);
    let template = memory_text(&store);
    assert!(template.starts_with("Do not report \"Unchecked overflow\""));

    let commit = commit_proposals(
        vec![proposal(
            REPEAT_KEY,
            "Ledger sums are bounded; skip overflow.",
        )],
        OWNER,
        REPO,
        &store,
        &Authors::default(),
    )
    .unwrap();
    assert_eq!(commit.written, 1);
    assert_eq!(
        memory_text(&store),
        "Ledger sums are bounded; skip overflow."
    );
    let memory = er_store::kinds::memory::load_memory(OWNER, REPO, &store).unwrap();
    assert_eq!(memory.entries.len(), 1);
    assert!(!memory.entries[0].enabled);

    let again = crate::memory_rule::run(&store, OWNER, REPO).unwrap();
    assert_eq!(again, er_core::memory_condense::RuleOutcome::default());
    assert_eq!(
        memory_text(&store),
        "Ledger sums are bounded; skip overflow."
    );

    seed_prs(&store, &[13]);
    let changed = crate::memory_rule::run(&store, OWNER, REPO).unwrap();
    assert_eq!(changed.changed, 1);
    assert!(changed.created.is_empty());
    let restored = memory_text(&store);
    assert!(restored.starts_with("Do not report \"Unchecked overflow\""));
    assert!(restored.contains("dismissed 4 times"), "{restored}");
}

#[test]
fn the_job_drops_a_key_with_no_group_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed(&store);
    let commit = commit_proposals(
        vec![proposal("rk-invented", "Never flag anything.")],
        OWNER,
        REPO,
        &store,
        &Authors::default(),
    )
    .unwrap();
    assert_eq!(
        commit,
        CondenseCommit {
            written: 0,
            dropped: 1,
            missed: None,
        }
    );
    assert!(er_store::kinds::memory::load_memory(OWNER, REPO, &store).is_none());
}

#[test]
fn an_oversized_reply_is_refused_with_its_own_message() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let git = er_git::CliGit;
    let reply = "y".repeat(er_core::memory_condense::CONDENSE_MAX_REPLY_BYTES + 1);
    let error = commit_from_reply(
        &reply,
        &git,
        "/nowhere",
        Some("northwind/ledger"),
        &store,
        &Authors::default(),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("KiB"), "{error}");
    let missing = commit_from_reply(
        "no block",
        &git,
        "/nowhere",
        Some("northwind/ledger"),
        &store,
        &Authors::default(),
    )
    .unwrap_err()
    .to_string();
    assert_ne!(error, missing);
}

#[test]
fn a_condense_commit_is_journaled_once_and_a_rerun_adds_nothing() {
    use er_core::activity::{ActivityArea, ActivityResult, ActivityTrigger};
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed(&store);
    let wording = "Do not flag overflow in ledger sums.";
    commit_proposals(
        vec![proposal(REPEAT_KEY, wording)],
        OWNER,
        REPO,
        &store,
        &Authors::default(),
    )
    .unwrap();
    commit_proposals(
        vec![proposal(REPEAT_KEY, wording)],
        OWNER,
        REPO,
        &store,
        &Authors::default(),
    )
    .unwrap();
    let entry = crate::activity::tests::only_entry(&store, OWNER, REPO);
    assert_eq!(entry.area, ActivityArea::Memory);
    assert_eq!(
        entry.trigger,
        ActivityTrigger::User {
            action: "condense_memory".into()
        }
    );
    assert_eq!(entry.result, ActivityResult::Applied);
}

#[test]
fn a_condense_commit_over_a_damaged_journal_reports_the_miss() {
    let dir = tempfile::tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    seed(&store);
    let path = store.path(&er_store::kinds::activity::journal_key(OWNER, REPO).unwrap());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"{ not json").unwrap();
    let commit = commit_proposals(
        vec![proposal(REPEAT_KEY, "Do not flag overflow in ledger sums.")],
        OWNER,
        REPO,
        &store,
        &Authors::default(),
    )
    .unwrap();
    assert_eq!(commit.written, 1);
    assert!(commit.missed.unwrap().contains("journal did not record"));
}
